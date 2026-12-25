use crate::crypto::{Key, base64url, digest, raw_digest, sha256, signed_bytes, to_base64url};
use crate::fault::{Check, fault, must};
use crate::format::{features, format};
use crate::read::read_loose;
use crate::schema::schemas;
use crate::value::Value;

pub(crate) fn shape(envelope: &Value) -> Check {
    let record = envelope.get("record");
    format(record, "mandate/decision/1.0")?;
    features(record)?;
    schemas().decision("envelope", envelope)?;
    kind(record)
}

fn kind(record: &Value) -> Check {
    let kind = record.get("kind").str();
    let set = |member: &str| !record.get(member).is_null();
    let of_run = !matches!(kind, "approve_package" | "erase");
    let of_package = kind != "erase";
    let fits = ["run", "revision", "command"].map(set) == [of_run; 3]
        && ["package", "binding"].map(set) == [of_package; 2]
        && set("payload") == (kind == "answer")
        && (kind != "approve_package" || record.get("subject") == record.get("package"));
    must(fits, "shape")
}

pub(crate) fn key_of(record: &Value, member_key: &Value) -> Check<Key> {
    let alg = record.get("alg");
    must(alg == member_key.get("alg"), "alg_mismatch")?;
    let der = base64url(member_key.get("public_key").str())?;
    must(raw_digest(&der) == member_key.get("key").str(), "bad_key")?;
    let key = Key::from_spki(&der)?;
    let fits = matches!(
        (alg.str(), &key),
        ("ed25519" | "webauthn-ed25519", Key::Ed25519(_))
            | ("webauthn-es256", Key::P256(_))
            | ("webauthn-rs256", Key::Rsa(_))
    );
    must(fits, "alg_mismatch")?;
    let (protection, rp_id) = match alg.str() {
        "ed25519" => ("software", Value::Null),
        _ => ("authenticator", Value::from("localhost")),
    };
    let sound = member_key.get("protection").str() == protection;
    must(sound && *member_key.get("rp_id") == rp_id, "bad_key")?;
    Ok(key)
}

pub(crate) fn check(envelope: &Value, keys: &[Value], context: &Value) -> Check<String> {
    shape(envelope)?;
    let record = envelope.get("record");
    let signature = envelope.get("signature");
    let at = context.get("at").str();
    let same = |member: &str| record.get(member) == context.get(member);

    let mut listed = keys.iter();
    let key = listed.find(|key| key.get("key") == record.get("key"));
    let key = key.ok_or(fault("unknown_key"))?;
    must(until(key.get("until"), at), "key_ended")?;
    must(key.get("member") == record.get("member"), "wrong_member")?;
    let holds = |list: &Value, item: &str| list.items().contains(record.get(item));
    must(holds(key.get("roles"), "role"), "role_not_held")?;
    let holders = context.get("holders");
    must(holders.is_null() || holds(holders, "key"), "key_not_bound")?;

    let id = digest(record);
    let verifier = key_of(signature, key)?;
    let origin = context.get("origin");
    let message = if signature.get("alg").str() == "ed25519" {
        must(origin.is_null(), "origin_mismatch")?;
        signed_bytes(record)
    } else {
        ceremony(signature, &id, origin, key.get("rp_id").str())?
    };
    verifier.verify(&message, &base64url(signature.get("sig").str())?)?;

    must(same("ledger"), "foreign_ledger")?;
    must(
        context.get("kinds").items().contains(record.get("kind")),
        "wrong_kind",
    )?;
    must(same("role"), "wrong_role")?;
    must(same("package"), "wrong_package")?;
    must(same("binding"), "wrong_binding")?;
    must(same("run"), "wrong_run")?;
    must(same("command"), "wrong_command")?;
    must(same("revision"), "stale_revision")?;
    must(same("subject"), "wrong_subject")?;
    must(same("payload"), "payload_mismatch")?;
    must(same("expires"), "wrong_deadline")?;
    must(same("shown"), "shown_mismatch")?;
    must(context.get("hidden").num() == 0, "not_visible_to_role")?;
    must(until(record.get("expires"), at), "expired")?;
    Ok(id)
}

pub(crate) fn until(limit: &Value, at: &str) -> bool {
    limit.text().is_none_or(|limit| at <= limit)
}

fn ceremony(signature: &Value, id: &str, origin: &Value, rp_id: &str) -> Check<Vec<u8>> {
    let client = base64url(signature.get("client_data_json").str())?;
    let data = read_loose(&client).ok();
    let data = data.filter(|data| matches!(data, Value::Object(_)));
    let data = data.ok_or(fault("bad_client_data"))?;
    must(data.get("type").str() == "webauthn.get", "wrong_ceremony")?;
    must(
        data.get("challenge").text() == challenge(id).as_deref(),
        "challenge_mismatch",
    )?;
    let from = data.get("origin");
    must(from.text().is_some() && from == origin, "origin_mismatch")?;
    let crossed = data.member("crossOrigin");
    must(
        crossed.is_none_or(|crossed| *crossed == Value::Bool(false)),
        "cross_origin",
    )?;
    let authenticator = base64url(signature.get("authenticator_data").str())?;
    let head = authenticator.first_chunk::<37>();
    let [party @ .., flags, _, _, _, _] = head.ok_or(fault("bad_authenticator_data"))?;
    must(party == sha256(rp_id.as_bytes()).as_slice(), "rp_mismatch")?;
    must(flags & 1 != 0, "user_not_present")?;
    must(flags & 4 != 0, "user_not_verified")?;
    Ok([authenticator.as_slice(), &sha256(&client)].concat())
}

fn challenge(id: &str) -> Option<String> {
    let digits = id.strip_prefix("sha256:")?.as_bytes();
    let byte = |pair: &[u8]| u8::from_str_radix(str::from_utf8(pair).ok()?, 16).ok();
    let bytes: Option<Vec<u8>> = digits.chunks(2).map(byte).collect();
    Some(to_base64url(&bytes?))
}
