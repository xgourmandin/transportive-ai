# The adapter between tai's generated tests (tests/spec/, locked) and the
# refund code. It only maps the spec's facts and actions onto the real
# RefundService; every expected value comes from the spec.
from __future__ import annotations

from dataclasses import asdict

from hypothesis import strategies as st
from refunds import RefundRequest, Refunded, RefundService
from tai_contract import Facts, Invariant, Value


def set_up(f: Facts) -> tuple[RefundService, RefundRequest]:
    """Builds the service state and the request from spec facts."""
    order = f["order"] if isinstance(f.get("order"), str) else "order-1"
    service = RefundService()
    if isinstance(f.get("refunds_executed"), int):
        service.record_executed(order, f["refunds_executed"])
    number = lambda key: f[key] if isinstance(f.get(key), (int, float)) and not isinstance(f[key], bool) else None  # noqa: E731
    request = RefundRequest(
        order=order,
        contract_type=f.get("contract.type"),
        paid=number("paid") or 0,
        days_used=number("days_used"),
        period_days=number("period_days"),
    )
    return service, request


class _Adapter:
    def __init__(self) -> None:
        self.reset()

    def reset(self) -> None:
        self.facts: Facts = {}
        self.outcome: dict[str, Value] = {}

    def set_context(self, context: str) -> None:
        # The context's facts (contract.type) arrive through set().
        pass

    def set(self, key: str, value: Value) -> None:
        self.facts[key] = value

    def perform(self, action: str) -> None:
        if action != "request_refund":
            raise ValueError(f"unknown action {action}")
        service, request = set_up(self.facts)
        self.outcome = asdict(service.request(request))

    def get(self, key: str) -> Value:
        return self.outcome[key]


adapter = _Adapter()


def contract_type(context: str) -> str:
    return "prorated" if context.startswith("contract.prorated") else "standard"


def _at_most_once(f: Facts, context: str) -> bool:
    # R-REFUND-001: a refund for an order is executed at most once. For any
    # order, prior refund count and amounts, two more requests never bring
    # the number of executed refunds above one, and every refusal says why.
    service, request = set_up({**f, "contract.type": contract_type(context)})
    already_refunded = 1 if service.executed_count(request.order) >= 1 else 0
    results = [service.request(request), service.request(request)]
    refunds = sum(isinstance(r, Refunded) for r in results)
    return already_refunded + refunds <= 1 and all(
        isinstance(r, Refunded) or r.rejected == "already_refunded" for r in results
    )


def _bounded(f: Facts, context: str) -> bool:
    # R-REFUND-005: an executed refund is never negative and never exceeds
    # the amount paid, whatever the days used, including past the period.
    service, request = set_up({**f, "contract.type": contract_type(context)})
    result = service.request(request)
    return isinstance(result, Refunded) and 0 <= result.refund <= request.paid


invariants: dict[str, Invariant] = {
    "R-REFUND-001": Invariant(
        strategy=st.fixed_dictionaries(
            {
                "order": st.text(min_size=1),
                "refunds_executed": st.integers(0, 3),
                "paid": st.integers(0, 1_000_000),
                "period_days": st.integers(1, 366),
                "days_used": st.integers(0, 366),
            }
        ),
        holds=_at_most_once,
    ),
    "R-REFUND-005": Invariant(
        strategy=st.fixed_dictionaries(
            {
                "paid": st.integers(0, 1_000_000),
                "period_days": st.integers(1, 366),
                "days_used": st.integers(0, 1000),
            }
        ),
        holds=_bounded,
    ),
}
