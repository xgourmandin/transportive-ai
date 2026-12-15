// Refunds for F-007 (POST /orders/{id}/refund), implemented from the
// context pack: .tai/context/F-007.md.
package refunds

enum class ContractType { STANDARD, PRORATED }

data class RefundRequest(
    val order: String,
    val contractType: ContractType,
    /** Amount paid for the period. */
    val paid: Double,
    /** Prorated contracts: days of the period already used. */
    val daysUsed: Int? = null,
    /** Prorated contracts: length of the billing period in days. */
    val periodDays: Int? = null,
)

sealed interface RefundResult

data class Refunded(val refund: Double) : RefundResult

data class Rejected(val rejected: String) : RefundResult

/** Executes refunds and remembers, per order, how many were executed. */
class RefundService {
    private val executed = mutableMapOf<String, Int>()

    /** Records refunds already executed for an order (e.g. loaded from storage). */
    fun recordExecuted(order: String, count: Int) {
        executed[order] = count
    }

    fun executedCount(order: String): Int = executed[order] ?: 0

    fun request(req: RefundRequest): RefundResult {
        // @rule R-REFUND-001: a refund for an order is executed at most once.
        if (executedCount(req.order) >= 1) return Rejected("already_refunded")
        val refund = refundAmount(req)
        // @rule R-REFUND-005: an executed refund stays between 0 and the amount paid.
        require(refund in 0.0..req.paid) { "refund $refund is outside 0..${req.paid}" }
        executed[req.order] = executedCount(req.order) + 1
        return Refunded(refund)
    }
}

fun refundAmount(req: RefundRequest): Double = when (req.contractType) {
    // @rule R-REFUND-002: standard contracts refund the full amount paid.
    ContractType.STANDARD -> req.paid
    // @rule R-REFUND-003: prorated contracts refund the unused share of the period.
    ContractType.PRORATED -> {
        val period = requireNotNull(req.periodDays) { "prorated refund needs period_days" }
        val used = requireNotNull(req.daysUsed) { "prorated refund needs days_used" }
        // @rule R-REFUND-004: once the period is used up, nothing is refunded.
        if (used >= period) 0.0 else req.paid * (period - used) / period
    }
}
