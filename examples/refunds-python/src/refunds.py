"""Refunds for F-007 (POST /orders/{id}/refund), implemented from the
context pack: .tai/context/F-007.md."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Literal

ContractType = Literal["standard", "prorated"]


@dataclass(frozen=True)
class RefundRequest:
    order: str
    contract_type: ContractType
    # Amount paid for the period.
    paid: float
    # Prorated contracts: days of the period already used.
    days_used: int | None = None
    # Prorated contracts: length of the billing period in days.
    period_days: int | None = None


@dataclass(frozen=True)
class Refunded:
    refund: float


@dataclass(frozen=True)
class Rejected:
    rejected: Literal["already_refunded"]


class RefundService:
    """Executes refunds and remembers, per order, how many were executed."""

    def __init__(self) -> None:
        self._executed: dict[str, int] = {}

    def record_executed(self, order: str, count: int) -> None:
        """Records refunds already executed for an order (e.g. loaded from storage)."""
        self._executed[order] = count

    def executed_count(self, order: str) -> int:
        return self._executed.get(order, 0)

    def request(self, req: RefundRequest) -> Refunded | Rejected:
        # @rule R-REFUND-001: a refund for an order is executed at most once.
        if self.executed_count(req.order) >= 1:
            return Rejected("already_refunded")
        refund = refund_amount(req)
        # @rule R-REFUND-005: an executed refund stays between 0 and the amount paid.
        if not 0 <= refund <= req.paid:
            raise ValueError(f"refund {refund} is outside 0..{req.paid}")
        self._executed[req.order] = self.executed_count(req.order) + 1
        return Refunded(refund)


def refund_amount(req: RefundRequest) -> float:
    if req.contract_type == "standard":
        # @rule R-REFUND-002: standard contracts refund the full amount paid.
        return req.paid
    # @rule R-REFUND-003: prorated contracts refund the unused share of the period.
    period, used = req.period_days, req.days_used
    if period is None or used is None:
        raise ValueError("prorated refund needs days_used and period_days")
    # @rule R-REFUND-004: once the period is used up, nothing is refunded.
    if used >= period:
        return 0
    return req.paid * (period - used) / period
