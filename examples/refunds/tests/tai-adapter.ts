// The adapter between tai's generated tests (tests/spec/, locked) and the
// refund code. It only maps the spec's facts and actions onto the real
// RefundService; every expected value comes from the spec.
import fc from "fast-check";
import { RefundService, type ContractType, type RefundRequest } from "../src/refund.ts";
import type { Adapter, Facts, Invariants } from "./spec/tai-contract.ts";

let facts: Facts = {};
let outcome: { [key: string]: unknown } = {};

/** Builds the service state and the request from spec facts. */
function setUp(f: Facts): { service: RefundService; request: RefundRequest } {
  const order = typeof f.order === "string" ? f.order : "order-1";
  const service = new RefundService();
  if (typeof f.refunds_executed === "number") {
    service.recordExecuted(order, f.refunds_executed);
  }
  const request: RefundRequest = {
    order,
    contractType: f["contract.type"] as ContractType,
    paid: typeof f.paid === "number" ? f.paid : 0,
    daysUsed: typeof f.days_used === "number" ? f.days_used : undefined,
    periodDays: typeof f.period_days === "number" ? f.period_days : undefined,
  };
  return { service, request };
}

export const adapter: Adapter = {
  reset() {
    facts = {};
    outcome = {};
  },
  setContext() {
    // The context's facts (contract.type) arrive through set().
  },
  set(key, value) {
    facts[key] = value;
  },
  perform(action) {
    if (action !== "request_refund") throw new Error(`unknown action ${action}`);
    const { service, request } = setUp(facts);
    outcome = { ...service.request(request) };
  },
  get(key) {
    return outcome[key];
  },
};

const contractType = (context: string): ContractType =>
  context.startsWith("contract.prorated") ? "prorated" : "standard";

export const invariants: Invariants = {
  // R-REFUND-001: a refund for an order is executed at most once. For any
  // order, prior refund count and amounts, two more requests never bring
  // the number of executed refunds above one, and every refusal says why.
  "R-REFUND-001": {
    arbitrary: fc.record({
      order: fc.string({ minLength: 1 }),
      refunds_executed: fc.nat({ max: 3 }),
      paid: fc.integer({ min: 0, max: 1_000_000 }),
      period_days: fc.integer({ min: 1, max: 366 }),
      days_used: fc.nat({ max: 366 }),
    }),
    holds(f, context) {
      const { service, request } = setUp({ ...f, "contract.type": contractType(context) });
      const alreadyRefunded = service.executedCount(request.order) >= 1 ? 1 : 0;
      const results = [service.request(request), service.request(request)];
      const refunds = results.filter((r) => "refund" in r).length;
      return (
        alreadyRefunded + refunds <= 1 &&
        results.every((r) => "refund" in r || r.rejected === "already_refunded")
      );
    },
  },
  // R-REFUND-005: an executed refund is never negative and never exceeds
  // the amount paid, whatever the days used, including past the period.
  "R-REFUND-005": {
    arbitrary: fc.record({
      paid: fc.integer({ min: 0, max: 1_000_000 }),
      period_days: fc.integer({ min: 1, max: 366 }),
      days_used: fc.nat({ max: 1000 }),
    }),
    holds(f, context) {
      const { service, request } = setUp({ ...f, "contract.type": contractType(context) });
      const result = service.request(request);
      return "refund" in result && result.refund >= 0 && result.refund <= request.paid;
    },
  },
};
