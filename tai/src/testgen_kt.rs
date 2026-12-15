//! The `cucumber-jvm` runner of `tai gen-tests`: Kotlin step definitions for
//! the generated `.feature` files (Cucumber-JVM) and kotest-property tests
//! for the invariants, all run on the JUnit Platform (Gradle, Maven).
//!
//! Written into the generated directory, all locked, all in package `tai`:
//!
//! - `TaiSteps.kt`: the fixed step vocabulary as Cucumber-JVM steps, calling
//!   the project's adapter, [`ADAPTER_PATH`]; it resets the adapter before
//!   every scenario.
//! - `TaiContract.kt`: the adapter's types and the helpers the generated
//!   tests share (a JSON literal parser, strict JSON equality, the property
//!   check).
//! - `TaiCucumberTest.kt`: a JUnit Platform suite that runs the `.feature`
//!   files of the generated directory with the Cucumber engine.
//! - `<FEATURE>InvariantsTest.kt`: one kotest property per invariant and
//!   context, tried on the rule's examples first.

use crate::load::Spec;
use crate::pack;
use crate::testgen::{one_line, GenFile};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Component, Path};

/// The Kotlin adapter the project writes, relative to the project directory.
pub const ADAPTER_PATH: &str = "tests/TaiAdapter.kt";

/// The step vocabulary, with the Kotlin adapter's method names.
const STEPS_DOC: &str = "\
  Given the context \"<context id>\"          -> adapter.setContext(id)
  And \"<key>\" is <value>                    -> adapter.set(key, value)
  When the action \"<action>\" is performed   -> adapter.perform(action)
  Then \"<key>\" should be <value>            -> same(adapter.get(key), value)";

/// The runner files of a feature (the `.feature` file is written by the caller).
pub(crate) fn files(
    spec: &Spec,
    p: &pack::Pack,
    governs: &BTreeMap<String, Vec<String>>,
    dir: &Path,
) -> Vec<GenFile> {
    vec![
        GenFile {
            path: dir.join("TaiSteps.kt"),
            content: steps_kt(),
        },
        GenFile {
            path: dir.join("TaiContract.kt"),
            content: CONTRACT_KT.to_string(),
        },
        GenFile {
            path: dir.join("TaiCucumberTest.kt"),
            content: suite_kt(dir),
        },
        GenFile {
            path: dir.join(format!("{}.kt", class_name(&p.feature))),
            content: invariants_kt(spec, p, governs),
        },
    ]
}

/// The property test class of a feature: `F-007` -> `F_007InvariantsTest`.
fn class_name(feature: &str) -> String {
    let mut s: String = feature
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if s.starts_with(|c: char| c.is_ascii_digit()) {
        s.insert(0, '_');
    }
    s.push_str("InvariantsTest");
    s
}

/// A Kotlin string literal (in double quotes), `$` escaped.
fn kt_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A spec value as a Kotlin expression of the values `parseJson` produces:
/// integers as `Long` (`java.math.BigInteger` past it), other numbers as
/// `Double`, lists and maps as `listOf`/`mapOf`.
fn kt_lit(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                format!("{i}L")
            } else if n.is_u64() {
                format!("java.math.BigInteger(\"{n}\")")
            } else {
                let text = n.to_string();
                if text.contains(['.', 'e', 'E']) {
                    text
                } else {
                    format!("{text}.0")
                }
            }
        }
        Value::String(s) => kt_str(s),
        Value::Array(items) => format!(
            "listOf<Any?>({})",
            items.iter().map(kt_lit).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(map) => kt_map(map.iter()),
    }
}

fn kt_map<'a>(entries: impl Iterator<Item = (&'a String, &'a Value)>) -> String {
    format!(
        "mapOf<String, Any?>({})",
        entries
            .map(|(k, v)| format!("{} to {}", kt_str(k), kt_lit(v)))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// A path relative to the project directory, with forward slashes.
fn slash(p: &Path) -> String {
    p.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn header(s: &mut String) {
    s.push_str("// GENERATED by tai — do not edit. Regenerate with: tai gen-tests <FEATURE>\n");
}

fn steps_kt() -> String {
    let mut s = String::new();
    header(&mut s);
    s.push_str(
        "//\n\
         // Cucumber-JVM step definitions for the fixed vocabulary of the generated\n\
         // .feature files. They only call the project's adapter, ",
    );
    let _ = writeln!(s, "{ADAPTER_PATH} (contract: TaiContract.kt):");
    s.push_str("//\n");
    for line in STEPS_DOC.lines() {
        let _ = writeln!(s, "// {line}");
    }
    s.push_str(
        r##"//
// Keys and values are JSON literals: strings in double quotes, numbers bare
// (120.0 and 120 are the same number), true, false, null, arrays, objects.
// `Then` compares with strict JSON equality: numbers exactly, no tolerance, and
// a boolean never equals a number. adapter.reset() runs before every scenario.
package tai

import io.cucumber.java.Before
import io.cucumber.java.en.Given
import io.cucumber.java.en.Then
import io.cucumber.java.en.When

class TaiSteps {
    @Before
    fun reset() {
        adapter.reset()
    }

    @Given("""^the context ("(?:[^"\\]|\\.)*")$""")
    fun context(context: String) {
        adapter.setContext(name(context))
    }

    @Given("""^("(?:[^"\\]|\\.)*") is (.+)$""")
    fun fact(key: String, value: String) {
        adapter.set(name(key), parseJson(value))
    }

    @When("""^the action ("(?:[^"\\]|\\.)*") is performed$""")
    fun action(action: String) {
        adapter.perform(name(action))
    }

    @Then("""^("(?:[^"\\]|\\.)*") should be (.+)$""")
    fun outcome(key: String, value: String) {
        val actual = adapter.get(name(key))
        if (!same(actual, parseJson(value))) {
            throw AssertionError("$key should be $value, got ${toJson(actual)}")
        }
    }

    private fun name(literal: String): String = parseJson(literal) as String
}
"##,
    );
    s
}

const CONTRACT_KT: &str = r##"// GENERATED by tai — do not edit. Regenerate with: tai gen-tests <FEATURE>
//
// The contract between the generated tests (this directory) and the
// project's adapter, tests/TaiAdapter.kt: the only test code the project,
// or its coding agent, writes. The adapter maps the generic steps onto the
// real code. It must call that code, never hold expected outputs.
//
// tests/TaiAdapter.kt, in package `tai`, declares:
//   val adapter: Adapter
//   val invariants: Map<String, Invariant>
package tai

import io.kotest.property.Arb
import io.kotest.property.checkAll
import java.math.BigDecimal
import java.math.BigInteger
import kotlinx.coroutines.runBlocking

/**
 * Named facts, as in a rule example's `given`. Values are what [parseJson]
 * produces: null, Boolean, Long (BigInteger past Long), Double, String,
 * List and Map.
 */
typealias Facts = Map<String, Any?>

/** Declared as `val adapter: Adapter` by tests/TaiAdapter.kt. */
interface Adapter {
    /** Before every scenario: forget everything from the previous one. */
    fun reset()

    /** `Given the context "<id>"`: the spec context the scenario runs in. */
    fun setContext(context: String)

    /** `And "<key>" is <value>`: a context fact or a fact of the example's `given`. */
    fun set(key: String, value: Any?)

    /** `When the action "<action>" is performed`: run the real code. */
    fun perform(action: String)

    /** `Then "<key>" should be <value>`: the observed value. */
    fun get(key: String): Any?
}

/**
 * Declared as `invariants[RULE_ID]` by tests/TaiAdapter.kt, one per
 * invariant rule of the feature.
 */
class Invariant(
    /** Draws facts in the vocabulary of the rule's examples (`given`). */
    val arb: Arb<Facts>,
    /** Runs the real code on the facts in the context; false or a throw fails. */
    val holds: (facts: Facts, context: String) -> Boolean,
)

/**
 * Checks an invariant in a context: on the rule's examples first, then on
 * facts drawn from its `arb`. On failure kotest prints the seed and the
 * shrunk facts.
 */
fun checkInvariant(id: String, statement: String, context: String, examples: List<Facts>) {
    val inv = invariants[id]
        ?: throw AssertionError(
            "tests/TaiAdapter.kt must declare invariants[\"$id\"] = Invariant(arb, holds) (see TaiContract.kt)"
        )
    fun check(facts: Facts) {
        if (!inv.holds(facts, context)) {
            throw AssertionError("$id ($statement) does not hold in $context for ${toJson(facts)}")
        }
    }
    examples.forEach(::check)
    runBlocking {
        checkAll(100, inv.arb) { facts -> check(facts) }
    }
}

/** Strict JSON equality: 120 == 120.0, but true != 1 and 0 != null. */
fun same(actual: Any?, expected: Any?): Boolean = when {
    actual == null || expected == null -> actual == null && expected == null
    actual is Boolean || expected is Boolean -> actual == expected
    actual is Number && expected is Number -> sameNumber(actual, expected)
    actual is CharSequence && expected is CharSequence -> actual.toString() == expected.toString()
    actual is List<*> && expected is List<*> ->
        actual.size == expected.size && actual.indices.all { same(actual[it], expected[it]) }
    actual is Map<*, *> && expected is Map<*, *> ->
        actual.keys == expected.keys && actual.keys.all { same(actual[it], expected[it]) }
    else -> false
}

private fun sameNumber(a: Number, b: Number): Boolean {
    val x = decimal(a)
    val y = decimal(b)
    return if (x != null && y != null) x.compareTo(y) == 0 else a.toDouble() == b.toDouble()
}

private fun decimal(n: Number): BigDecimal? = when (n) {
    is BigDecimal -> n
    is BigInteger -> BigDecimal(n)
    is Double -> if (n.isFinite()) BigDecimal(n.toString()) else null
    is Float -> if (n.isFinite()) BigDecimal(n.toString()) else null
    else -> BigDecimal.valueOf(n.toLong())
}

/** A value as JSON text, for messages. */
fun toJson(value: Any?): String = when (value) {
    null -> "null"
    is Boolean, is Number -> value.toString()
    is CharSequence -> quote(value.toString())
    is List<*> -> value.joinToString(", ", "[", "]") { toJson(it) }
    is Map<*, *> -> value.entries.joinToString(", ", "{", "}") { "${quote(it.key.toString())}: ${toJson(it.value)}" }
    else -> value.toString()
}

private fun quote(s: String): String = buildString {
    append('"')
    for (c in s) {
        when {
            c == '"' -> append("\\\"")
            c == '\\' -> append("\\\\")
            c == '\n' -> append("\\n")
            c < ' ' -> append("\\u%04x".format(c.code))
            else -> append(c)
        }
    }
    append('"')
}

/**
 * Parses a JSON literal: null, true, false, numbers (Long for integers,
 * BigInteger past Long, Double with a fraction or an exponent), strings,
 * arrays (List) and objects (Map, in order).
 */
fun parseJson(text: String): Any? = JsonParser(text).parse()

private class JsonParser(private val s: String) {
    private var i = 0

    fun parse(): Any? {
        val v = value()
        space()
        if (i != s.length) fail("trailing text")
        return v
    }

    private fun fail(what: String): Nothing =
        throw IllegalArgumentException("not a JSON literal ($what at offset $i): $s")

    private fun space() {
        while (i < s.length && s[i] in " \t\r\n") i++
    }

    private fun at(c: Char): Boolean = i < s.length && s[i] == c

    private fun expect(c: Char) {
        if (!at(c)) fail("expected '$c'")
        i++
    }

    private fun value(): Any? {
        space()
        if (i >= s.length) fail("unexpected end")
        return when (val c = s[i]) {
            '{' -> obj()
            '[' -> array()
            '"' -> string()
            't' -> word("true", true)
            'f' -> word("false", false)
            'n' -> word("null", null)
            else -> if (c == '-' || c in '0'..'9') number() else fail("unexpected '$c'")
        }
    }

    private fun word(w: String, v: Any?): Any? {
        if (!s.startsWith(w, i)) fail("expected $w")
        i += w.length
        return v
    }

    private fun obj(): Map<String, Any?> {
        expect('{')
        val m = LinkedHashMap<String, Any?>()
        space()
        if (at('}')) {
            i++
            return m
        }
        while (true) {
            space()
            if (!at('"')) fail("expected a key")
            val k = string()
            space()
            expect(':')
            m[k] = value()
            space()
            if (at(',')) {
                i++
                continue
            }
            expect('}')
            return m
        }
    }

    private fun array(): List<Any?> {
        expect('[')
        val l = ArrayList<Any?>()
        space()
        if (at(']')) {
            i++
            return l
        }
        while (true) {
            l.add(value())
            space()
            if (at(',')) {
                i++
                continue
            }
            expect(']')
            return l
        }
    }

    private fun string(): String {
        expect('"')
        val b = StringBuilder()
        while (true) {
            if (i >= s.length) fail("unterminated string")
            when (val c = s[i++]) {
                '"' -> return b.toString()
                '\\' -> {
                    if (i >= s.length) fail("unterminated escape")
                    when (val e = s[i++]) {
                        '"' -> b.append('"')
                        '\\' -> b.append('\\')
                        '/' -> b.append('/')
                        'b' -> b.append('\b')
                        'f' -> b.append('\u000C')
                        'n' -> b.append('\n')
                        'r' -> b.append('\r')
                        't' -> b.append('\t')
                        'u' -> {
                            val hex = s.substring(i, minOf(i + 4, s.length))
                            val code = hex.takeIf { it.length == 4 }?.toIntOrNull(16) ?: fail("bad \\u escape")
                            b.append(code.toChar())
                            i += 4
                        }
                        else -> fail("bad escape '\\$e'")
                    }
                }
                else -> if (c < ' ') fail("control character in string") else b.append(c)
            }
        }
    }

    private fun number(): Any {
        val start = i
        while (i < s.length && (s[i] in '0'..'9' || s[i] in "+-.eE")) i++
        val t = s.substring(start, i)
        if (!NUMBER.matches(t)) fail("bad number '$t'")
        return if (t.any { it in ".eE" }) t.toDouble() else t.toLongOrNull() ?: BigInteger(t)
    }

    private companion object {
        val NUMBER = Regex("-?(0|[1-9][0-9]*)(\\.[0-9]+)?([eE][+-]?[0-9]+)?")
    }
}
"##;

fn suite_kt(dir: &Path) -> String {
    let mut s = String::new();
    header(&mut s);
    s.push_str(
        r#"//
// Runs the generated .feature files of this directory with the Cucumber
// engine (glue: package `tai`, the steps of TaiSteps.kt). The directory is
// relative to the project directory, which is the working directory of
// Gradle's and Maven's test tasks.
package tai

import io.cucumber.junit.platform.engine.Constants.GLUE_PROPERTY_NAME
import org.junit.platform.suite.api.ConfigurationParameter
import org.junit.platform.suite.api.IncludeEngines
import org.junit.platform.suite.api.SelectDirectories
import org.junit.platform.suite.api.Suite

@Suite
@IncludeEngines("cucumber")
"#,
    );
    let _ = writeln!(s, "@SelectDirectories({})", kt_str(&slash(dir)));
    s.push_str(
        r#"@ConfigurationParameter(key = GLUE_PROPERTY_NAME, value = "tai")
class TaiCucumberTest
"#,
    );
    s
}

fn invariants_kt(spec: &Spec, p: &pack::Pack, governs: &BTreeMap<String, Vec<String>>) -> String {
    let f = &p.feature;
    let class = class_name(f);
    let mut s = String::new();
    let _ = writeln!(
        s,
        "// GENERATED by tai from spec hash {} — do not edit.",
        p.spec_hash
    );
    let _ = writeln!(s, "// Regenerate with: tai gen-tests {f}");
    s.push_str(
        r#"//
// Property tests for the invariants governing this feature. For each
// invariant and each context, kotest draws facts from the adapter's
// `invariants[RULE].arb` and requires `invariants[RULE].holds(facts,
// context)` to return true without throwing. The rule's examples (`given`)
// are tried first. On failure kotest prints the seed and the shrunk facts.
package tai

import org.junit.jupiter.api.DynamicTest
import org.junit.jupiter.api.TestFactory

"#,
    );
    let _ = writeln!(s, "class {class} {{");
    s.push_str(
        r#"    private class Rule(
        val id: String,
        val statement: String,
        val contexts: List<String>,
        val examples: List<Facts>,
    )

    private val rules = listOf<Rule>(
"#,
    );
    for inv in &p.invariants {
        let Some(ctxs) = governs.get(&inv.id) else {
            continue;
        };
        let rule = &spec.rules[&inv.id].item;
        let examples: Vec<String> = rule
            .examples
            .iter()
            .map(|e| kt_map(e.given.iter()))
            .collect();
        let _ = writeln!(s, "        Rule(");
        let _ = writeln!(s, "            id = {},", kt_str(&inv.id));
        let _ = writeln!(
            s,
            "            statement = {},",
            kt_str(&one_line(&rule.statement))
        );
        let _ = writeln!(
            s,
            "            contexts = listOf({}),",
            ctxs.iter()
                .map(|c| kt_str(c))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let _ = writeln!(
            s,
            "            examples = listOf<Facts>({}),",
            examples.join(", ")
        );
        let _ = writeln!(s, "        ),");
    }
    s.push_str(
        r#"    )

    @TestFactory
    fun invariants(): List<DynamicTest> = rules.flatMap { rule ->
        rule.contexts.map { context ->
            DynamicTest.dynamicTest("${rule.id} holds in $context: ${rule.statement}") {
                checkInvariant(rule.id, rule.statement, context, rule.examples)
            }
        }
    }
}
"#,
    );
    s
}

/// A starting point for [`ADAPTER_PATH`].
pub(crate) fn adapter_template(spec: &Spec, feature: &str) -> String {
    let mut s = String::from(
        r#"// The adapter between tai's generated tests and this project's code: the
// only test code written by hand (or by the coding agent). The generated
// tests are locked; the verifier reviews this file line by line.
//
// - Map facts and actions onto the REAL code. Never compute or hardcode
//   expected outputs here: the expected values come from the spec.
// - `get` returns what the real code produced, unchanged.
//
// The build must compile this directory (tests/) as test sources, for
// example in build.gradle.kts: kotlin { sourceSets { test { kotlin.srcDir("tests") } } }
package tai

import io.kotest.property.Arb
import io.kotest.property.arbitrary.bind
import io.kotest.property.arbitrary.int

class ProjectAdapter : Adapter {
    private var context = ""
    private val facts = mutableMapOf<String, Any?>()
    private val outcome = mutableMapOf<String, Any?>()

    override fun reset() {
        context = ""
        facts.clear()
        outcome.clear()
    }

    override fun setContext(context: String) {
        this.context = context
    }

    override fun set(key: String, value: Any?) {
        facts[key] = value
    }

    override fun perform(action: String) {
        TODO("call the real code for \"$action\" in $context with ${toJson(facts)}")
    }

    override fun get(key: String): Any? = outcome[key]
}

val adapter: Adapter = ProjectAdapter()

val invariants: Map<String, Invariant> = mapOf(
"#,
    );
    if let Some(p) = pack::build(spec, feature) {
        for inv in &p.invariants {
            let _ = writeln!(
                s,
                "    // {}: {}\n    // {} to Invariant(Arb.bind(Arb.int(0..3), ...) {{ ... -> mapOf(...) }}) {{ facts, context -> ... }},",
                inv.id,
                one_line(&inv.statement),
                kt_str(&inv.id)
            );
        }
    }
    s.push_str(")\n");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn kotlin_literals() {
        assert_eq!(
            kt_lit(&json!({"a": [1, 2.5, true, null], "b\"$c": "x\\y\n"})),
            r#"mapOf<String, Any?>("a" to listOf<Any?>(1L, 2.5, true, null), "b\"\$c" to "x\\y\n")"#
        );
        assert_eq!(
            kt_lit(&json!(u64::MAX)),
            "java.math.BigInteger(\"18446744073709551615\")"
        );
        assert_eq!(kt_lit(&json!(120.0)), "120.0");
        assert_eq!(kt_str("\u{1}"), "\"\\u0001\"");
    }

    #[test]
    fn class_names() {
        assert_eq!(class_name("F-007"), "F_007InvariantsTest");
        assert_eq!(class_name("7up"), "_7upInvariantsTest");
    }
}
