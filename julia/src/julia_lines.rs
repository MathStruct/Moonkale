//! The part of a generated Julia program that tells Moonkale what it found
//! (Moonkale ADR-0035: one JSON object a line).

/// `moonkale_send`, `moonkale_number`, `moonkale_fail` and the `start` line
/// of a run of this `kind`. They need nothing beyond Julia, and their names
/// begin with `moonkale_`, which no variable may.
pub(crate) fn sender(kind: &str) -> String {
    format!(
        r#"# What Moonkale reads (its ADR-0035): one JSON line for each message.
moonkale_send(tag, rest = "") = (println("{{\"moonkale\":\"", tag, "\"", rest, "}}"); flush(stdout))
moonkale_number(x) = isfinite(x) ? string(Float64(x)) : isnan(x) ? "\"NaN\"" : x > 0 ? "\"Inf\"" : "\"-Inf\""
function moonkale_fail(err)
    text = map(c -> c < ' ' || c == '"' || c == '\\' ? ' ' : c, first(sprint(showerror, err), 2000))
    moonkale_send("end", ",\"ok\":false,\"message\":\"" * text * "\"")
end
moonkale_send("start", ",\"v\":1,\"kind\":\"{kind}\",\"title\":\"factor graph\"")
"#
    )
}
