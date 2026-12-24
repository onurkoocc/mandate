//! A connector's write tool marked `irreversible`, and E0405 in language 0.8
//! (spec/assurance.md "A connector's irreversible write tool", "E0405 in
//! 0.8"): what a conformance case cannot say alone, the same program as 0.8
//! and as 0.7 side by side. No TypeScript reads 0.8, so every expectation is
//! written by hand.

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use mandate_check::{CheckOptions, check};
use mandate_ir::canonicalize;
use mandate_syntax::{SourceKind, parse_mdt, print_program};

/// The 0.8 message of E0405.
const MESSAGE_0_8: &str = "needs an argument at a parameter of type Verified, verified by a contract whose accept criterion a person approves, with the verified variable itself among the contract's arguments; from mandate/0.8 an earlier human.approve does not count (§6.3).";

/// A program of `version` with the connector `shop`, whose `place_order`
/// takes an order of type `order` and is marked `irreversible` when `marked`,
/// the irreversible effect `ship`, four contracts on an order, `extra`
/// definitions, and the workflow `Placing(params)` whose body is `body`.
fn shop(version: &str, order: &str, marked: bool, extra: &str, params: &str, body: &str) -> String {
    let mark = if marked { "    irreversible\n" } else { "" };
    format!(
        "mandate @ {version}

module example.assurance.shop @ 0.1

use std.{{git, human, tool}}

role owner \"Owner\"

type Order = {{ sku: Text, quantity: Int }}

capability Pr = git.pr(\"example/app\")
capability Place = tool.call(shop, place_order)

/// A shop that takes orders.
connector shop = mcp(\"https://shop.example.com/mcp\")
  version \"1.0\"
  class   internal
{{
  tool find_order(key: Text) -> Untrusted<Option<Text>>
    read_only

  tool place_order(order: {order}, key: Text) -> Receipt<Text>
    critical
{mark}    idempotency key key
    retry_class reconcilable
    reconcile by find_order
}}

effect ship(o: Verified<Order>) -> Receipt<Text>
  requires caps git.pr(\"example/app\")
  critical
  irreversible
  idempotency required

/// An order the owner approves.
contract Approved(o: Order) {{
  accept approved \"The owner approves the order\" by human.approve(role: owner)
}}

/// An order of at least one item.
contract Counted(o: Order) {{
  accept counted \"The order has an item\" by static o.quantity >= 1
}}

/// An order of at least one item, which the owner keeps.
contract Kept(o: Order) {{
  accept counted \"The order has an item\" by static o.quantity >= 1
  invariant kept \"The owner keeps it\" by human.approve(role: owner)
}}

/// An order the owner approves, of one item or more unless waived.
contract Waivable(o: Order) {{
  accept approved \"The owner approves the order\" by human.approve(role: owner)
  accept counted \"The order has an item\"
    by static o.quantity >= 1
    waive by owner
}}
{extra}
/// Places an order.
workflow Placing({params}) -> Bool
  caps   Pr, Place
  budget {{ steps: 8 }}
{{
{body}  true
}}
"
    )
}

/// `code at path` of each error of `text`.
fn errors(text: &str) -> Vec<String> {
    check(text, SourceKind::Mdt, &CheckOptions::default())
        .diagnostics
        .iter()
        .filter(|d| d.severity == mandate_ir::Severity::Error)
        .map(|d| format!("{} at {}", d.code, d.at.path.as_deref().unwrap_or("")))
        .collect()
}

/// `E0405 at /defs/Placing/body/<i>/value` for each `i`.
fn e0405(at: &[usize]) -> Vec<String> {
    at.iter()
        .map(|i| format!("MDT-E0405 at /defs/Placing/body/{i}/value"))
        .collect()
}

/// A call of the marked tool with `x`.
fn place(x: &str) -> String {
    format!("  let r = effect shop.place_order({x}) idempotent_by o.sku\n")
}

#[test]
fn an_unverified_order_to_the_marked_tool_is_e0405_with_the_0_8_message() {
    let text = shop("0.8", "Order", true, "", "o: Order", &place("o"));
    let found = check(&text, SourceKind::Mdt, &CheckOptions::default()).diagnostics;
    let e: Vec<_> = found
        .iter()
        .filter(|d| d.severity == mandate_ir::Severity::Error)
        .collect();
    assert_eq!(e.len(), 1, "{found:?}");
    let d = e.first().unwrap();
    assert_eq!(d.code, "MDT-E0405");
    assert_eq!(d.at.path.as_deref(), Some("/defs/Placing/body/0/value"));
    assert_eq!(
        d.message,
        format!(
            "Irreversible effect shop.place_order {MESSAGE_0_8} Missing here: shop.place_order has no parameter of type Verified."
        )
    );
}

#[test]
fn the_message_of_e0405_says_which_condition_is_missing() {
    for (body, missing) in [
        (
            "  effect ship(o: o) idempotent_by o.sku\n",
            "no positional argument stands at that parameter",
        ),
        (
            "  let v = verify o against Counted(o)\n  effect ship(v) idempotent_by o.sku\n",
            "the argument there was not verified by a contract a person approves",
        ),
        (
            "  let v = verify o against Waivable(o)\n  effect ship(v) idempotent_by o.sku\n",
            "a person may waive what the argument there was verified against",
        ),
        (
            "  let v = verify Order { sku: o.sku, quantity: 1 } against Approved(o)\n  effect ship(v) idempotent_by o.sku\n",
            "the argument there is not the value the person saw, which is the verify's own value, of a variable given to its contract",
        ),
    ] {
        let text = shop("0.8", "Order", true, "", "o: Order", body);
        let found = check(&text, SourceKind::Mdt, &CheckOptions::default()).diagnostics;
        let said: Vec<_> = found
            .iter()
            .filter(|d| d.code == "MDT-E0405")
            .map(|d| d.message.clone())
            .collect();
        assert_eq!(
            said,
            [format!(
                "Irreversible effect ship {MESSAGE_0_8} Missing here: {missing}."
            )]
        );
    }
}

#[test]
fn the_order_the_owner_saw_meets_e0405_at_a_verified_parameter() {
    let seen = format!("  let v = verify o against Approved(o)\n{}", place("v"));
    for order in ["Verified<Order, Approved>", "Verified<Order>"] {
        let text = shop("0.8", order, true, "", "o: Order", &seen);
        assert!(errors(&text).is_empty(), "{order}: {:?}", errors(&text));
    }
    // At a parameter of type `Order` the runtime checks no evidence.
    let text = shop("0.8", "Order", true, "", "o: Order", &seen);
    assert_eq!(errors(&text), e0405(&[1]));
}

#[test]
fn the_approval_of_another_value_is_e0405_in_0_8() {
    let effects = format!(
        "{}  let s = effect ship(v) idempotent_by o.sku\n  let m = effect git.merge(v) idempotent_by o.sku\n",
        place("v")
    );
    for verified in [
        "  let v = verify o against Approved(d)\n",
        "  let v = verify Order { sku: o.sku, quantity: 1 } against Approved(Order { sku: o.sku, quantity: 1 })\n",
    ] {
        let body = format!("{verified}{effects}");
        let text = shop(
            "0.8",
            "Verified<Order>",
            true,
            "",
            "o: Order, d: Order",
            &body,
        );
        assert_eq!(errors(&text), e0405(&[1, 2, 3]), "{verified}");
        // In 0.7 the same value meets it.
        let body = format!("{verified}  let m = effect git.merge(v) idempotent_by o.sku\n");
        let text = shop(
            "0.7",
            "Verified<Order>",
            false,
            "",
            "o: Order, d: Order",
            &body,
        );
        assert!(errors(&text).is_empty(), "{verified}: {:?}", errors(&text));
    }
}

#[test]
fn the_seen_value_is_carried_by_a_binding_a_read_and_a_join_of_it_alone() {
    let order = "Verified<Order, Approved>";
    let verified =
        "  let v = verify o against Approved(o)\n  let w = verify o against Approved(d)\n";
    let extra = "\ntype Mode = Strict | Loose\n\ntype Holder = { order: Verified<Order, Approved> }\n\n/// The order, as it was given.\nfn same(o: Verified<Order, Approved>) -> Verified<Order, Approved> ! {} {\n  o\n}\n";
    let params = "o: Order, d: Order, m: Mode";
    let clean = [
        "  let u = v\n",
        "  let u = switch m {\n    Strict => v\n    Loose => v\n  }\n",
        "  let u = switch m {\n    _ => {\n      if o.quantity > 1 {\n        v\n      } else {\n        v\n      }\n    }\n  }\n",
    ];
    for how in clean {
        let body = format!("{verified}{how}{}", place("u"));
        let text = shop("0.8", order, true, extra, params, &body);
        assert!(errors(&text).is_empty(), "{how}: {:?}", errors(&text));
    }
    let refused = [
        "  let u = switch m {\n    Strict => v\n    Loose => w\n  }\n",
        "  let u = switch m {\n    _ => {\n      if o.quantity > 1 {\n        v\n      } else {\n        w\n      }\n    }\n  }\n",
        "  let u = verify o against Approved(o) on unmet(c) => w\n",
        "  let u = Holder { order: v }.order\n",
        "  let u = same(v)\n",
    ];
    for how in refused {
        let body = format!("{verified}{how}{}", place("u"));
        let text = shop("0.8", order, true, extra, params, &body);
        assert_eq!(errors(&text), e0405(&[3]), "{how}");
    }
}

#[test]
fn a_person_in_an_invariant_alone_meets_e0405_in_no_version() {
    let body = "  let v = verify o against Kept(o)\n  let s = effect ship(v) idempotent_by o.sku\n";
    for version in ["0.8", "0.7"] {
        let text = shop(version, "Verified<Order>", false, "", "o: Order", body);
        assert_eq!(errors(&text), e0405(&[1]), "{version}");
    }
}

#[test]
fn an_earlier_human_approve_meets_e0405_before_0_8_only() {
    for approve in [
        "  let a = human.approve(role: owner)\n",
        "  let a = true or human.approve(role: owner)\n",
        "  let a = false and human.approve(role: owner)\n",
    ] {
        let counted = format!("{approve}  let c = verify o against Counted(o)\n");
        let body = format!(
            "{counted}{}  let s = effect ship(c) idempotent_by o.sku\n  let m = effect git.merge(c) idempotent_by o.sku\n",
            place("c")
        );
        let text = shop("0.8", "Verified<Order>", true, "", "o: Order", &body);
        assert_eq!(errors(&text), e0405(&[2, 3, 4]), "{approve}");
        let body = format!(
            "{counted}  let s = effect ship(c) idempotent_by o.sku\n  let m = effect git.merge(c) idempotent_by o.sku\n"
        );
        let text = shop("0.7", "Verified<Order>", false, "", "o: Order", &body);
        assert!(errors(&text).is_empty(), "{approve}: {:?}", errors(&text));
    }
}

#[test]
fn a_waivable_order_to_the_marked_tool_is_e1505_and_e0405() {
    let body = format!("  let v = verify o against Waivable(o)\n{}", place("v"));
    let text = shop("0.8", "Verified<Order>", true, "", "o: Order", &body);
    assert_eq!(
        errors(&text),
        [
            "MDT-E1505 at /defs/Placing/body/1/value/args/0/value",
            "MDT-E0405 at /defs/Placing/body/1/value"
        ]
    );
}

/// The IR of `text`, which parses.
fn ir(text: &str) -> mandate_ir::Value {
    parse_mdt(text).program.unwrap()
}

/// The tool `t` of the connector `shop` in `program`.
fn tool<'v>(program: &'v mandate_ir::Value, t: &str) -> &'v mandate_ir::Value {
    program
        .get("defs")
        .and_then(|d| d.get("shop"))
        .and_then(|c| c.get("tools"))
        .and_then(|ts| ts.get(t))
        .unwrap()
}

#[test]
fn the_mark_is_in_the_ir_only_when_written_and_survives_a_round_trip() {
    let marked = shop("0.8", "Order", true, "", "o: Order", "");
    let p = ir(&marked);
    assert_eq!(
        tool(&p, "place_order").get("irreversible"),
        Some(&mandate_ir::Value::Bool(true))
    );
    let printed = print_program(&p).unwrap();
    assert!(
        printed.contains("    critical\n    irreversible\n"),
        "{printed}"
    );
    assert_eq!(canonicalize(&ir(&printed)), canonicalize(&p));
    let unmarked = ir(&shop("0.8", "Order", false, "", "o: Order", ""));
    assert_eq!(tool(&unmarked, "place_order").get("irreversible"), None);
}

/// The member `key` of the object `v`, to change in place.
fn member<'v>(v: &'v mut mandate_ir::Value, key: &str) -> Option<&'v mut mandate_ir::Value> {
    match v {
        mandate_ir::Value::Object(m) => m.get_mut(key),
        _ => None,
    }
}

#[test]
fn the_mark_in_an_ir_of_0_6_or_0_7_is_e0104_at_the_member() {
    // The schemas of 0.6 and 0.7 have no such member (a case of conformance
    // would be a case of 0.7, which the record of the facade counts).
    for version in ["0.6", "0.7"] {
        let mut p = ir(&shop(version, "Order", false, "", "o: Order", ""));
        let tool = member(&mut p, "defs")
            .and_then(|d| member(d, "shop"))
            .and_then(|c| member(c, "tools"))
            .and_then(|ts| member(ts, "place_order"))
            .unwrap();
        if let mandate_ir::Value::Object(t) = tool {
            t.insert("irreversible", true);
        }
        let text = mandate_ir::stringify(&mandate_ir::JsValue::from(&p)).unwrap();
        let found: Vec<String> = check(&text, SourceKind::Json, &CheckOptions::default())
            .diagnostics
            .iter()
            .map(|d| format!("{} at {}", d.code, d.at.path.as_deref().unwrap_or("")))
            .collect();
        assert_eq!(
            found,
            ["MDT-E0104 at /defs/shop/tools/place_order/irreversible"],
            "{version}"
        );
    }
}

/// A connector of 0.8 whose tools use `irreversible` as a name everywhere a
/// name is read.
const NAMES: &str = "mandate @ 0.8\n\nmodule m @ 0.1\n\ntype Order = { sku: Text }\n\n/// A shop.\nconnector shop = mcp(\"https://shop.example.com/mcp\")\n  version \"1.0\"\n  class   internal\n{\n  tool irreversible(irreversible: Order, key: Text) -> Receipt<Text>\n    critical\n    idempotency key key\n    retry_class idempotent\n\n  tool place_order(order: Order, key: Text) -> Receipt<Text>\n    critical\n    idempotency key key\n    retry_class idempotent\n    compensation irreversible\n}\n\n/// Gives back a number.\nfn f(n: Int) -> Int ! {} {\n  let irreversible = n\n  irreversible\n}\n";

#[test]
fn irreversible_stays_a_name_where_a_name_is_read() {
    let p = ir(NAMES);
    let named = tool(&p, "irreversible");
    assert_eq!(named.get("irreversible"), None);
    assert_eq!(
        tool(&p, "place_order").get("compensation"),
        Some(&mandate_ir::Value::String("irreversible".to_owned()))
    );
    assert_eq!(tool(&p, "place_order").get("irreversible"), None);
    assert!(errors(NAMES).is_empty(), "{:?}", errors(NAMES));
}

#[test]
fn the_mark_beside_a_compensation_checks_and_keeps_both() {
    let with = |c: &str| {
        shop("0.8", "Order", true, "", "o: Order", "").replace(
            "    reconcile by find_order\n",
            &format!("    reconcile by find_order\n    compensation {c}\n"),
        )
    };
    let text = with("cancel_order").replace(
        "  tool find_order(",
        "  tool cancel_order(order: Order, key: Text) -> Receipt<Text>\n    critical\n    idempotency key key\n    retry_class idempotent\n\n  tool find_order(",
    );
    assert!(errors(&text).is_empty(), "{:?}", errors(&text));
    let p = ir(&text);
    let t = tool(&p, "place_order");
    assert_eq!(t.get("irreversible"), Some(&mandate_ir::Value::Bool(true)));
    assert_eq!(
        t.get("compensation"),
        Some(&mandate_ir::Value::String("cancel_order".to_owned()))
    );
    assert_eq!(
        canonicalize(&ir(&print_program(&p).unwrap())),
        canonicalize(&p)
    );
    // A compensation that is no write tool of the connector.
    assert_eq!(
        errors(&with("find_order")),
        ["MDT-E1401 at /defs/shop/tools/place_order/compensation"]
    );
}

#[test]
fn a_functions_result_meets_e0405_in_0_8_whatever_its_final_returns_handler_gives() {
    // The handler of a final `return` is not checked against the function's
    // result (docs/KNOWN-LIMITS.md); a function's result carries no person's
    // sight of a value, so it is no way around E0405.
    let extra = "\n/// The order the owner approved, or one merely counted.\nfn pick(o: Order) -> Verified<Order, Approved> ! {} {\n  let v = verify o against Approved(o)\n  return v\n  on error(e) => verify o against Counted(o)\n}\n";
    let body = format!("  let p = pick(o)\n{}", place("p"));
    let text = shop(
        "0.8",
        "Verified<Order, Approved>",
        true,
        extra,
        "o: Order",
        &body,
    );
    assert_eq!(errors(&text), e0405(&[1]));
}

/// `Placing`, whose order `v` is verified at its `let` and given, on an
/// error, what `handler` gives, then placed.
fn handled(handler: &str) -> String {
    let body = format!(
        "  let restart = verify o against Approved(o)\n  let v = verify o against Approved(o)\n  on error(e) => {handler}\n{}",
        place("v")
    );
    shop(
        "0.8",
        "Verified<Order, Approved>",
        true,
        "",
        "o: Order",
        &body,
    )
}

#[test]
fn a_handler_whose_unknown_an_error_stands_for_costs_no_second_e0405() {
    // `restart(max: 1)` calls the value `restart` (E0120): the handler's
    // value is an unknown that error stands for, which adds nothing to the
    // join, so `v` is still the value the person saw.
    assert_eq!(
        errors(&handled("restart(max: 1)")),
        ["MDT-E0120 at /defs/Placing/body/2/then/callee"]
    );
    // The same handler giving the earlier verified value, which no error
    // stands for: the join is of two values a person saw.
    assert!(errors(&handled("restart")).is_empty());
}

#[test]
fn a_handler_whose_unknown_no_diagnostic_stands_for_is_e0405() {
    // The fault's payload is a value the checker cannot type and did not
    // refuse (silent): it takes away that `v` is the value the person saw.
    let found = errors(&handled("e"));
    assert!(
        found.contains(&"MDT-E0405 at /defs/Placing/body/3/value".to_owned()),
        "{found:?}"
    );
    // A diagnostic stands for an unknown only where the checker refused the
    // form (an error); `silent` is set by the form, never by a warning.
    let text = handled("restart(max: 1)");
    let refused: Vec<_> = check(&text, SourceKind::Mdt, &CheckOptions::default())
        .diagnostics
        .into_iter()
        .filter(|d| d.code == "MDT-E0120")
        .collect();
    assert_eq!(refused.len(), 1);
    assert!(
        refused
            .iter()
            .all(|d| d.severity == mandate_ir::Severity::Error)
    );
}

/// A module of 0.7 whose `pick` gives back `b` or, from its handler, the
/// name its handled `let` binds, which names nothing where the run reads it.
const PICKERS: &str = "mandate @ 0.7\n\nmodule example.library.pickers @ 1.0\n\n/// Gives back b.\npub fn pick(b: Int) -> Int ! {} {\n  let y = b\n  on error(e) => y\n}\n";

#[test]
fn an_older_modules_function_result_meets_no_e0405_in_0_8() {
    // In 0.8 the handler of `pick` is typed in the scope the run uses, where
    // `y` is the unknown value, and no check reports it (a stated limit);
    // the result of `pick` is a function's result, which never meets E0405,
    // so the program is refused and the run never reaches the effect.
    let p = mandate_syntax::load(PICKERS, SourceKind::Mdt)
        .program
        .unwrap();
    let mut m = mandate_check::Modules::new();
    m.insert("example.library.pickers".to_owned(), p);
    let opts = CheckOptions {
        modules: Some(&m),
        ..CheckOptions::default()
    };
    let body = format!("  let p = pick(o.quantity)\n{}", place("p"));
    let text = shop("0.8", "Int", true, "", "o: Order", &body).replace(
        "use std.{git, human, tool}\n",
        "use std.{git, human, tool}\nuse example.library.pickers.{pick}\n",
    );
    let found: Vec<String> = check(&text, SourceKind::Mdt, &opts)
        .diagnostics
        .iter()
        .filter(|d| d.severity == mandate_ir::Severity::Error)
        .map(|d| format!("{} at {}", d.code, d.at.path.as_deref().unwrap_or("")))
        .collect();
    assert_eq!(found, e0405(&[1]));
}

/// A library module of 0.8 whose connector's write tool is marked.
const SHOPS: &str = "mandate @ 0.8\n\nmodule example.library.shops @ 1.0\n\npub type Order = { sku: Text }\n\n/// A shop.\npub connector shop = mcp(\"https://shop.example.com/mcp\")\n  version \"1.0\"\n  class   internal\n{\n  tool place_order(order: Order, key: Text) -> Receipt<Text>\n    critical\n    irreversible\n    idempotency key key\n    retry_class idempotent\n}\n";

#[test]
fn a_program_of_0_7_that_imports_the_marked_tools_module_is_e1609() {
    let p = mandate_syntax::load(SHOPS, SourceKind::Mdt)
        .program
        .unwrap();
    let mut m = mandate_check::Modules::new();
    m.insert("example.library.shops".to_owned(), p);
    let opts = CheckOptions {
        modules: Some(&m),
        ..CheckOptions::default()
    };
    let text = "mandate @ 0.7\n\nmodule example.main @ 0.1\n\nuse example.library.shops.{shop, Order}\n\n/// Gives back a number.\nfn f(n: Int) -> Int ! {} {\n  n\n}\n";
    let found: Vec<String> = check(text, SourceKind::Mdt, &opts)
        .diagnostics
        .iter()
        .filter(|d| d.severity == mandate_ir::Severity::Error)
        .map(|d| format!("{} at {}", d.code, d.at.path.as_deref().unwrap_or("")))
        .collect();
    assert_eq!(found, ["MDT-E1609 at /uses/0"]);
}

#[test]
fn a_program_that_uses_the_word_as_a_name_reads_the_same_in_0_7_and_0_8() {
    // The IR of the names program as 0.7 is its IR as 0.8, but for the
    // version: the word is a name in both, and adds no member.
    let older = NAMES.replacen("mandate @ 0.8", "mandate @ 0.7", 1);
    let as_0_7 = canonicalize(&ir(&older));
    let as_0_8 = canonicalize(&ir(NAMES));
    assert_eq!(as_0_7.replace("mandate/0.7", "mandate/0.8"), as_0_8);
    assert!(errors(&older).is_empty(), "{:?}", errors(&older));
}

/// The library `example.library.shops` of 0.8 with a `pub` workflow that
/// places an order the owner approves, its tool marked when `marked`.
fn shops_module(marked: bool) -> mandate_check::Modules {
    let mark = if marked { "    irreversible\n" } else { "" };
    let text = format!(
        "mandate @ 0.8\n\nmodule example.library.shops @ 1.0\n\nuse std.{{human, tool}}\n\npub role owner \"Owner\"\n\npub type Order = {{ sku: Text }}\n\n/// A shop.\npub connector shop = mcp(\"https://shop.example.com/mcp\")\n  version \"1.0\"\n  class   internal\n{{\n  tool place_order(order: Verified<Order, Approved>, key: Text) -> Receipt<Text>\n    critical\n{mark}    idempotency key key\n    retry_class idempotent\n}}\n\ncapability Place = tool.call(shop, place_order)\n\n/// An order the owner approves.\ncontract Approved(o: Order) {{\n  accept approved \"The owner approves the order\" by human.approve(role: owner)\n}}\n\n/// Places an order once the owner approves it.\npub workflow Placing(o: Order) -> Bool\n  caps   Place\n  budget {{ steps: 4 }}\n{{\n  let approved = verify o against Approved(o)\n  let placed = effect shop.place_order(approved) idempotent_by o.sku\n  true\n}}\n"
    );
    let l = mandate_syntax::load(&text, SourceKind::Mdt);
    assert!(
        l.diagnostics
            .iter()
            .all(|d| d.severity != mandate_ir::Severity::Error),
        "{:?}",
        l.diagnostics
    );
    let mut m = mandate_check::Modules::new();
    m.insert("example.library.shops".to_owned(), l.program.unwrap());
    m
}

fn shops_signature(marked: bool) -> mandate_check::library::signature::Signature {
    let m = shops_module(marked);
    let reach = mandate_check::modules::reach_of_modules(&m);
    mandate_check::library::signature::signature(&m, &m, &reach)
}

fn widened(old: bool, new: bool) -> Vec<String> {
    mandate_check::library::signature::widenings(&shops_signature(old), &shops_signature(new))
        .iter()
        .map(|w| format!("{} {}", w.what, w.text))
        .collect()
}

#[test]
fn the_signature_records_the_mark_and_either_change_of_it_widens() {
    let entry =
        mandate_ir::stringify(&mandate_ir::JsValue::Object(shops_signature(true).to_js())).unwrap();
    assert!(
        entry.contains("\"write idempotent, irreversible\""),
        "{entry}"
    );
    let unmarked =
        mandate_ir::stringify(&mandate_ir::JsValue::Object(shops_signature(false).to_js()))
            .unwrap();
    assert!(!unmarked.contains("irreversible"), "{unmarked}");
    // Given: the tool's class and the workflow's effect, a major version and
    // the owner's acceptance of governance (both read these widenings).
    assert_eq!(
        widened(false, true),
        [
            "effect ~ example.library.shops.Placing: effect shop.place_order critical → irreversible",
            "tool ~ connector example.library.shops.shop.place_order: write idempotent → write idempotent, irreversible",
        ]
    );
    // Taken away: the tool's class widens too.
    assert_eq!(
        widened(true, false),
        [
            "tool ~ connector example.library.shops.shop.place_order: write idempotent, irreversible → write idempotent"
        ]
    );
    assert!(widened(true, true).is_empty());
}

/// Two modes of an order.
const MODE: &str = "\ntype Mode = Strict | Loose\n";

#[test]
fn a_side_of_unknown_type_keeps_no_approval_unless_an_error_or_a_return_stands_for_it() {
    // The binding's type is an inline enum, which has no type: the value is
    // unknown, verified only by a rule a program states. No error stands for
    // it, so the join is not the order a person saw.
    let order = "Verified<Order>";
    let params = "o: Order, m: Mode";
    let unknown = "  let x: enum { A, B } = verify o against Counted(o)\n  let v = switch m {\n    Strict => verify o against Approved(o)\n    Loose => x\n  }\n";
    let text = shop(
        "0.8",
        order,
        true,
        MODE,
        params,
        &format!("{unknown}{}", place("v")),
    );
    assert_eq!(errors(&text), e0405(&[2]));
    // A side that returns gives the join nothing: the other side is the value.
    let returned = "  let v = switch m {\n    Strict => verify o against Approved(o)\n    Loose => {\n      return false\n    }\n  }\n";
    let text = shop(
        "0.8",
        order,
        true,
        MODE,
        params,
        &format!("{returned}{}", place("v")),
    );
    assert!(errors(&text).is_empty(), "{:?}", errors(&text));
}

#[test]
fn only_a_positional_argument_gives_or_meets_the_approval_in_0_8() {
    // The run binds a contract's, an effect's and a tool's parameters from the
    // positional arguments only: a named one is what the person never saw.
    let order = "Verified<Order>";
    let named_contract = "  let v = verify o against Approved(o: o)\n";
    let text = shop(
        "0.8",
        order,
        true,
        "",
        "o: Order",
        &format!("{named_contract}{}", place("v")),
    );
    assert_eq!(errors(&text), e0405(&[1]));
    let named_tool = "  let v = verify o against Approved(o)\n  let r = effect shop.place_order(order: v) idempotent_by o.sku\n";
    let text = shop("0.8", order, true, "", "o: Order", named_tool);
    assert_eq!(errors(&text), e0405(&[1]));
    let positional = "  let v = verify o against Approved(o)\n";
    let text = shop(
        "0.8",
        order,
        true,
        "",
        "o: Order",
        &format!("{positional}{}", place("v")),
    );
    assert!(errors(&text).is_empty(), "{:?}", errors(&text));
}

#[test]
fn a_value_made_otherwise_than_by_a_carrier_is_not_the_value_a_person_saw() {
    let order = "Verified<Order, Approved>";
    // A binding of its own declared type carries it.
    let own = "  let v: Verified<Order, Approved> = verify o against Approved(o)\n";
    let text = shop(
        "0.8",
        order,
        true,
        "",
        "o: Order",
        &format!("{own}{}", place("v")),
    );
    assert!(errors(&text).is_empty(), "{:?}", errors(&text));
    // A binding of another declared type does not (E0212 for its contract).
    let other = "  let v: Verified<Order, Counted> = verify o against Approved(o)\n";
    let text = shop(
        "0.8",
        order,
        true,
        "",
        "o: Order",
        &format!("{other}{}", place("v")),
    );
    let mut want = vec![
        "MDT-E0212 at /defs/Placing/body/0/value".to_owned(),
        "MDT-E0212 at /defs/Placing/body/1/value/args/0/value".to_owned(),
    ];
    want.extend(e0405(&[1]));
    assert_eq!(errors(&text), want);
    // An operator's value, a loop's, and what an escalation's or a pause's
    // answer stands for when the contract is not met: none is what the
    // person saw.
    let refused = [
        "  let a = verify o against Approved(o)\n  let v = -a\n",
        "  let v = verify o against Approved(o) on unmet(c) => pause\n  let w = v\n",
        "  let v = verify o against Approved(o) on unmet(c) => escalate human(\"Open: {c}\")\n  let w = v\n",
    ];
    for how in refused {
        let used = if how.contains("let w") { "w" } else { "v" };
        let lines = how.lines().count();
        let text = shop(
            "0.8",
            order,
            true,
            "",
            "o: Order",
            &format!("{how}{}", place(used)),
        );
        assert_eq!(errors(&text), e0405(&[lines]), "{how}");
    }
}

#[test]
fn a_binding_of_the_values_own_type_keeps_it_when_the_value_is_a_text_literal() {
    // A text literal's type keeps the literal (K68), which no declared type
    // can write: it is still the value's own type.
    let extra = "\n/// A text the owner approves.\ncontract TextOk(t: Text) {\n  accept approved \"The owner approves the text\" by human.approve(role: owner)\n}\n";
    let order = "Verified<Text, TextOk>";
    let literal = "  let s = \"wire $1000\"\n";
    let own = "  let v: Verified<Text, TextOk> = verify s against TextOk(s)\n";
    let text = shop(
        "0.8",
        order,
        true,
        extra,
        "o: Order",
        &format!("{literal}{own}{}", place("v")),
    );
    assert!(errors(&text).is_empty(), "{:?}", errors(&text));
    // Another declared type is still not the value a person saw (E0212 for
    // its contract, as before 0.8).
    let other = "  let v: Verified<Text> = verify s against TextOk(s)\n";
    let text = shop(
        "0.8",
        order,
        true,
        extra,
        "o: Order",
        &format!("{literal}{other}{}", place("v")),
    );
    let mut want = vec!["MDT-E0212 at /defs/Placing/body/2/value/args/0/value".to_owned()];
    want.extend(e0405(&[2]));
    assert_eq!(errors(&text), want);
}

#[test]
fn a_binding_names_the_values_own_type_through_an_alias_of_an_argument_only() {
    let order = "Verified<Order, Approved>";
    // An alias of an argument is the same type, in both versions.
    let at_arg = "  let v: Verified<Ord, Approved> = verify o against Approved(o)\n";
    for (version, marked) in [("0.8", true), ("0.7", false)] {
        let text = shop(
            version,
            order,
            marked,
            "\ntype Ord = Order\n",
            "o: Order",
            &format!("{at_arg}{}", place("v")),
        );
        assert!(errors(&text).is_empty(), "{version}: {:?}", errors(&text));
    }
    // An alias of the whole type is no match in 0.7 (E0201), and stays none.
    let whole = "  let v: ApprovedOrder = verify o against Approved(o)\n";
    let extra = "\ntype ApprovedOrder = Verified<Order, Approved>\n";
    let body = format!("{whole}{}", place("v"));
    let before = errors(&shop("0.7", order, false, extra, "o: Order", &body));
    assert!(!before.is_empty());
    let mut want = before;
    want.extend(e0405(&[1]));
    assert_eq!(
        errors(&shop("0.8", order, true, extra, "o: Order", &body)),
        want
    );
}

#[test]
fn an_alias_that_names_itself_ends_the_comparison_of_a_binding_with_diagnostics() {
    // `type A = List<A>` has no end: the comparison of the declared type
    // with the value's gives up (no match, so no approval carried) instead
    // of following it forever.
    let extra = "\ntype A = List<A>\n\n/// A value the owner approves.\ncontract Seen(a: enum { X }) {\n  accept approved \"The owner approves it\" by human.approve(role: owner)\n}\n\n/// Another contract of the same kind.\ncontract Other(a: enum { X }) {\n  accept approved \"The owner approves it\" by human.approve(role: owner)\n}\n";
    let order = "Verified<enum { X }, Seen>";
    let body = format!(
        "  let v: Verified<A, Other> = verify x against Seen(x)\n{}",
        place("v")
    );
    let params = "o: Order, x: A";
    let before = errors(&shop("0.7", order, false, extra, params, &body));
    assert_eq!(
        before,
        [
            "MDT-E0212 at /defs/Placing/body/0/value",
            "MDT-E0212 at /defs/Placing/body/1/value/args/0/value"
        ]
    );
    let mut want = before;
    want.extend(e0405(&[1]));
    assert_eq!(
        errors(&shop("0.8", order, true, extra, params, &body)),
        want
    );
    // A chain of aliases that ends is followed to its end.
    let chain = "  let v: Verified<O1, Approved> = verify o against Approved(o)\n";
    for (version, marked) in [("0.8", true), ("0.7", false)] {
        let text = shop(
            version,
            "Verified<Order, Approved>",
            marked,
            "\ntype O2 = Order\n\ntype O1 = O2\n",
            "o: Order",
            &format!("{chain}{}", place("v")),
        );
        assert!(errors(&text).is_empty(), "{version}: {:?}", errors(&text));
    }
}

#[test]
fn a_constant_is_never_the_value_a_person_saw() {
    // `verify` of a constant is no run-time value (the runtime refuses it),
    // and a constant is no carrier of 0.8's facts: whatever its form.
    let order = "Verified<Order, Approved>";
    let seen = "  let v = verify o against Approved(o)\n";
    let text = shop(
        "0.8",
        order,
        true,
        "",
        "o: Order",
        &format!("{seen}{}", place("v")),
    );
    assert!(errors(&text).is_empty(), "{:?}", errors(&text));
    let base = "\nlet O0: Order = Order { sku: \"a\", quantity: 1 }\n\n";
    for constant in [
        "let C = verify O0 against Approved(O0)",
        "let C: Verified<Order, Approved> = verify O0 against Approved(O0)",
    ] {
        let extra = format!("{base}{constant}\n");
        let text = shop("0.8", order, true, &extra, "o: Order", &place("C"));
        assert_eq!(errors(&text), e0405(&[0]), "{constant}");
        // Before 0.8 the tool is not marked and the same constant checks.
        let text = shop("0.7", order, false, &extra, "o: Order", &place("C"));
        assert!(errors(&text).is_empty(), "{constant}: {:?}", errors(&text));
    }
}

/// `program` as the JSON of its IR, with the name `from` of a parameter
/// written as `to`, loaded again.
fn renamed(text: &str, from: &str, to: &str) -> String {
    let json = canonicalize(&ir(text));
    let renamed = json.replace(
        &format!("{{\"name\":\"{from}\""),
        &format!("{{\"name\":\"{to}\""),
    );
    assert_ne!(json, renamed, "{from}");
    renamed
}

/// `code at path` of each error of the JSON `json`.
fn json_errors(json: &str) -> Vec<String> {
    check(json, SourceKind::Json, &CheckOptions::default())
        .diagnostics
        .iter()
        .filter(|d| d.severity == mandate_ir::Severity::Error)
        .map(|d| format!("{} at {}", d.code, d.at.path.as_deref().unwrap_or("")))
        .collect()
}

#[test]
fn a_parameter_name_twice_in_an_ir_of_0_8_is_e0121() {
    let twice = "\n/// An order the owner approves, beside another.\ncontract Twice(o: Order, other: Order) {\n  accept approved \"The owner approves the order\" by human.approve(role: owner)\n}\n";
    let body = format!("  let t = verify o against Twice(o, d)\n{}", place("t"));
    let text = shop(
        "0.8",
        "Verified<Order>",
        true,
        twice,
        "o: Order, d: Order",
        &body,
    );
    assert!(errors(&text).is_empty(), "{:?}", errors(&text));
    // The contract's second parameter named as its first: which value the
    // person saw is no longer one.
    let json = renamed(&text, "other", "o");
    assert_eq!(
        json_errors(&json),
        ["MDT-E0121 at /defs/Twice/params/1/name"]
    );
    // So for a tool's.
    let json = renamed(&text, "order", "key");
    assert_eq!(
        json_errors(&json),
        ["MDT-E0121 at /defs/shop/tools/place_order/params/1/name"]
    );
    // An IR of 0.7 gives what 1.0.0 gives (unmarked, so that only the names
    // differ).
    let older = shop(
        "0.7",
        "Verified<Order>",
        false,
        twice,
        "o: Order, d: Order",
        &body,
    );
    let json = renamed(&older, "other", "o");
    assert!(json_errors(&json).is_empty(), "{:?}", json_errors(&json));
}

#[test]
fn a_parameter_name_twice_in_a_definition_a_program_of_0_8_imports_is_e0121_at_its_use() {
    let module = "mandate @ 0.7\n\nmodule example.library.pickers @ 1.0\n\n/// Gives back b.\npub fn pick(b: Int, c: Int) -> Int ! {} {\n  b\n}\n";
    let json = renamed(module, "c", "b");
    let p = mandate_syntax::load(&json, SourceKind::Json)
        .program
        .unwrap();
    let mut m = mandate_check::Modules::new();
    m.insert("example.library.pickers".to_owned(), p);
    let opts = CheckOptions {
        modules: Some(&m),
        ..CheckOptions::default()
    };
    let main = |version: &str| {
        format!(
            "mandate @ {version}\n\nmodule example.main @ 0.1\n\nuse example.library.pickers.{{pick}}\n\n/// Picks.\nfn f(n: Int) -> Int ! {{}} {{\n  pick(n, n)\n}}\n"
        )
    };
    let found = |text: &str| -> Vec<String> {
        check(text, SourceKind::Mdt, &opts)
            .diagnostics
            .iter()
            .filter(|d| d.severity == mandate_ir::Severity::Error)
            .map(|d| format!("{} at {}", d.code, d.at.path.as_deref().unwrap_or("")))
            .collect()
    };
    assert_eq!(found(&main("0.8")), ["MDT-E0121 at /uses/0"]);
    assert!(found(&main("0.7")).is_empty(), "{:?}", found(&main("0.7")));
}

/// A program of `version` that releases a change of the component `api`:
/// the std effects `deploy` and `migrate`, the declared irreversible effect
/// `publish`, and the workflow `Releasing(c: Change)` whose body is `body`.
fn release(version: &str, body: &str) -> String {
    format!(
        "mandate @ {version}

module example.assurance.release @ 0.1

use std.{{git, human, component, env}}

role owner           \"Owner\"
role api_owner       \"API owner\"
role release_manager \"Release manager\"

type Change = {{ files: List<Text> }}
type Plan   = {{ summary: Text }}

component api {{
  repo  \"example/api\"
  root  \"/work/api\"
  lang  ts
  owner role \"api_owner\"
}}

environment prod {{
  class internal
  authorize deploy by human(role: \"release_manager\")
}}

capability Pr    = git.pr(\"example/api\")
capability Ship  = env.deploy(prod)
capability Move  = env.migrate(prod)
capability Repos = component.repo(api)

effect publish(c: Verified<Change>) -> Receipt<Text>
  requires caps git.pr(\"example/api\")
  critical
  irreversible
  idempotency required

/// The owner approves the change.
contract Ready(c: Change) {{
  accept owned \"The owner approves the change\" by human.approve(role: owner)
}}

/// A change names its files.
contract Listed(c: Change) {{
  accept listed \"The change names its files\" by static true
}}

/// A plan says what changes.
contract Planned(p: Plan) {{
  accept said \"The plan says what changes\" by static true
}}

/// Releases a change.
workflow Releasing(c: Change) -> Text
  caps   Pr, Ship, Move, Repos
  budget {{ steps: 8, asks: 5 }}
{{
{body}  \"released\"
}}
"
    )
}

/// `code at path` of each error of `text`, paths under `/defs/Releasing/body`
/// written from `body`.
fn release_errors(text: &str) -> Vec<String> {
    errors(text)
        .iter()
        .map(|e| e.replace("/defs/Releasing/body", "body"))
        .collect()
}

#[test]
fn deploy_migrate_and_a_declared_effect_in_a_change_set_meet_e0405_as_0_8_says() {
    // Approved by the owner, given whole and by position: no E0405.
    let ready = "  let ok = verify c against Ready(c)\n";
    // A person's approval earlier in the body, and the change given as
    // verified by a rule alone: E0405 in 0.8 only.
    let earlier =
        "  let seen = human.approve(role: owner)\n  let ok = verify c against Listed(c)\n";
    let plan =
        "  let plan = verify Plan { summary: \"p\" } against Planned(Plan { summary: \"p\" })\n";
    let uses = [
        (
            "  let d = effect deploy(ok, prod) idempotent_by \"ship\"\n",
            "/value",
        ),
        (
            "  let d = effect migrate(ok, prod) idempotent_by \"move\"\n",
            "/value",
        ),
        (
            "  let d = changeset(plan) {\n    member api = publish(ok)\n    order api\n    approve role \"owner\"\n  } idempotent_by \"land\"\n",
            "/value/members/api",
        ),
    ];
    for (used, at) in uses {
        let body = format!("{plan}{ready}{used}");
        let text = release("0.8", &body);
        assert!(
            release_errors(&text).is_empty(),
            "{used}: {:?}",
            release_errors(&text)
        );
        let body = format!("{plan}{earlier}{used}");
        assert_eq!(
            release_errors(&release("0.8", &body)),
            [format!("MDT-E0405 at body/3{at}")],
            "{used}"
        );
        let older = release_errors(&release("0.7", &body));
        assert!(older.is_empty(), "{used}: {older:?}");
    }
    // A member given the change by name: the run binds it from no position,
    // so the person's approval is not of what the member is given.
    let named = "  let d = changeset(plan) {\n    member api = publish(c: ok)\n    order api\n    approve role \"owner\"\n  } idempotent_by \"land\"\n";
    let found = release_errors(&release("0.8", &format!("{plan}{ready}{named}")));
    assert!(
        found.contains(&"MDT-E0405 at body/2/value/members/api".to_owned()),
        "{found:?}"
    );
}

/// A pattern that places one order through `commit`, verified against
/// `accepted`.
const PLACE_ONE: &str = "\n/// Places one order, verified against `accepted`.\npattern PlaceOne(\n  accepted: contract(Order),\n  commit:   effect(Verified<Order, accepted>) -> Receipt<Text>\n) -> Bool\n{\n  let o = Order { sku: \"a\", quantity: 1 }\n  let v = verify o against accepted(o)\n  let r = effect commit(v) idempotent_by o.sku\n  true\n}\n\n/// Places one order through the pattern.\nworkflow Patterned = PlaceOne(accepted: ACCEPTED, commit: shop.place_order)\n  caps   Place\n  budget { steps: 8 }\n";

#[test]
fn a_patterns_expansion_meets_e0405_in_0_8() {
    let with = |c: &str| {
        shop(
            "0.8",
            "Verified<Order>",
            true,
            &PLACE_ONE.replace("ACCEPTED", c),
            "o: Order",
            "",
        )
    };
    let approved = errors(&with("Approved"));
    assert!(approved.is_empty(), "{approved:?}");
    let counted = errors(&with("Counted"));
    assert_eq!(counted.len(), 1, "{counted:?}");
    assert!(
        counted
            .iter()
            .all(|e| e.starts_with("MDT-E0405 at /defs/Patterned")),
        "{counted:?}"
    );
}
