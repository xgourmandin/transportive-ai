// The adapter between tai's generated tests (tests/spec/, locked) and the
// refund code. It only maps the spec's facts and actions onto the real
// RefundService; every expected value comes from the spec.
package tai

import io.kotest.property.Arb
import io.kotest.property.arbitrary.bind
import io.kotest.property.arbitrary.int
import io.kotest.property.arbitrary.string
import refunds.ContractType
import refunds.RefundRequest
import refunds.RefundResult
import refunds.RefundService
import refunds.Refunded
import refunds.Rejected

/** Builds the service state and the request from spec facts. */
fun setUp(f: Facts): Pair<RefundService, RefundRequest> {
    val order = f["order"] as? String ?: "order-1"
    val service = RefundService()
    (f["refunds_executed"] as? Number)?.let { service.recordExecuted(order, it.toInt()) }
    val request = RefundRequest(
        order = order,
        contractType = when (f["contract.type"]) {
            "standard" -> ContractType.STANDARD
            "prorated" -> ContractType.PRORATED
            else -> error("unknown contract.type ${f["contract.type"]}")
        },
        paid = (f["paid"] as? Number)?.toDouble() ?: 0.0,
        daysUsed = (f["days_used"] as? Number)?.toInt(),
        periodDays = (f["period_days"] as? Number)?.toInt(),
    )
    return service to request
}

/** The result as spec facts: `refund` or `rejected`. */
fun outcomeOf(result: RefundResult): Facts = when (result) {
    is Refunded -> mapOf("refund" to result.refund)
    is Rejected -> mapOf("rejected" to result.rejected)
}

class RefundsAdapter : Adapter {
    private val facts = mutableMapOf<String, Any?>()
    private var outcome: Facts = emptyMap()

    override fun reset() {
        facts.clear()
        outcome = emptyMap()
    }

    override fun setContext(context: String) {
        // The context's facts (contract.type) arrive through set().
    }

    override fun set(key: String, value: Any?) {
        facts[key] = value
    }

    override fun perform(action: String) {
        require(action == "request_refund") { "unknown action $action" }
        val (service, request) = setUp(facts)
        outcome = outcomeOf(service.request(request))
    }

    override fun get(key: String): Any? = outcome[key]
}

val adapter: Adapter = RefundsAdapter()

fun contractType(context: String): String =
    if (context.startsWith("contract.prorated")) "prorated" else "standard"

val invariants: Map<String, Invariant> = mapOf(
    // R-REFUND-001: a refund for an order is executed at most once. For any
    // order, prior refund count and amounts, two more requests never bring
    // the number of executed refunds above one, and every refusal says why.
    "R-REFUND-001" to Invariant(
        Arb.bind(
            Arb.string(1..20),
            Arb.int(0..3),
            Arb.int(0..1_000_000),
            Arb.int(1..366),
            Arb.int(0..366),
        ) { order, executed, paid, period, used ->
            mapOf(
                "order" to order,
                "refunds_executed" to executed,
                "paid" to paid,
                "period_days" to period,
                "days_used" to used,
            )
        },
    ) { f, context ->
        val (service, request) = setUp(f + ("contract.type" to contractType(context)))
        val alreadyRefunded = if (service.executedCount(request.order) >= 1) 1 else 0
        val results = listOf(service.request(request), service.request(request))
        alreadyRefunded + results.count { it is Refunded } <= 1 &&
            results.all { it is Refunded || (it as Rejected).rejected == "already_refunded" }
    },
    // R-REFUND-005: an executed refund is never negative and never exceeds
    // the amount paid, whatever the days used, including past the period.
    "R-REFUND-005" to Invariant(
        Arb.bind(Arb.int(0..1_000_000), Arb.int(1..366), Arb.int(0..1000)) { paid, period, used ->
            mapOf("paid" to paid, "period_days" to period, "days_used" to used)
        },
    ) { f, context ->
        val (service, request) = setUp(f + ("contract.type" to contractType(context)))
        val result = service.request(request)
        result is Refunded && result.refund in 0.0..request.paid
    },
)
