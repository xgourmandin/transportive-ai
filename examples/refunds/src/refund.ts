// Refunds for F-007 (POST /orders/{id}/refund), implemented from the
// context pack: .tai/context/F-007.md.

export type ContractType = "standard" | "prorated";

export interface RefundRequest {
  order: string;
  contractType: ContractType;
  /** Amount paid for the period. */
  paid: number;
  /** Prorated contracts: days of the period already used. */
  daysUsed?: number;
  /** Prorated contracts: length of the billing period in days. */
  periodDays?: number;
}

export type RefundResult = { refund: number } | { rejected: "already_refunded" };

/** Executes refunds and remembers, per order, how many were executed. */
export class RefundService {
  private readonly executed = new Map<string, number>();

  /** Records refunds already executed for an order (e.g. loaded from storage). */
  recordExecuted(order: string, count: number): void {
    this.executed.set(order, count);
  }

  executedCount(order: string): number {
    return this.executed.get(order) ?? 0;
  }

  request(req: RefundRequest): RefundResult {
    // @rule R-REFUND-001: a refund for an order is executed at most once.
    if (this.executedCount(req.order) >= 1) {
      return { rejected: "already_refunded" };
    }
    const refund = refundAmount(req);
    // @rule R-REFUND-005: an executed refund stays between 0 and the amount paid.
    if (!(refund >= 0 && refund <= req.paid)) {
      throw new Error(`refund ${refund} is outside 0..${req.paid}`);
    }
    this.executed.set(req.order, this.executedCount(req.order) + 1);
    return { refund };
  }
}

export function refundAmount(req: RefundRequest): number {
  switch (req.contractType) {
    case "standard":
      // @rule R-REFUND-002: standard contracts refund the full amount paid.
      return req.paid;
    case "prorated": {
      // @rule R-REFUND-003: prorated contracts refund the unused share of the period.
      const period = req.periodDays;
      const used = req.daysUsed;
      if (period === undefined || used === undefined) {
        throw new Error("prorated refund needs daysUsed and periodDays");
      }
      // @rule R-REFUND-004: once the period is used up, nothing is refunded.
      if (used >= period) {
        return 0;
      }
      return (req.paid * (period - used)) / period;
    }
  }
}
