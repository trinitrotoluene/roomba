use tokio::sync::mpsc;

use super::*;
use crate::api::fake::{FakeApi, Respond};
use crate::auth::MemoryStore;

const SIGN_IN: Ticket = Ticket(1);

async fn changer(answers: impl IntoIterator<Item = Respond>) -> (FakeApi, Changer) {
    let api = FakeApi::start(answers).await;
    let (inputs, _) = mpsc::channel(8);
    let store = Arc::new(MemoryStore::default());
    let tokens = Arc::new(Tokens::new(api.client(), store, inputs, None));
    tokens.hold_in(SIGN_IN, "first").await;
    let changer = Changer::new(api.client(), tokens);
    (api, changer)
}

fn count(api: &FakeApi, operation: &str) -> usize {
    let asked = api.asked();
    let same = asked.iter().filter(|it| it.operation == operation);
    same.count()
}

fn plans(all: &[(&str, &str, u32)]) -> Respond {
    let all = all.iter().map(|(slug, name, quantity)| {
        json!({ "slug": slug, "name": name, "targets": [{ "item": "1", "quantity": quantity, "attempts": null }] })
    });
    Respond::With(json!({ "data": { "mySavedCraftPlans": all.collect::<Vec<_>>() } }))
}

fn refusal(words: &str, code: Option<&str>) -> Respond {
    let extensions = code.map_or(json!({}), |code| json!({ "code": code }));
    Respond::With(
        json!({ "data": null, "errors": [{ "message": words, "extensions": extensions }] }),
    )
}

fn target(quantity: u32) -> Target {
    let item = "1".to_owned();
    Target { item, quantity }
}

const OLD: (&str, &str, u32) = ("Old0000001", "Rope", 5);

#[tokio::test]
async fn a_lost_answer_to_a_creation_makes_no_second_plan() {
    let new = ("New0000001", "Rope", 5);
    let (api, changer) = changer([
        plans(&[OLD]),
        // Neither the creation nor the look for it is answered.
        Respond::Nothing,
        Respond::Nothing,
        plans(&[new, OLD]),
    ])
    .await;
    let make = || changer.run(SIGN_IN, Wish::Make(target(5)), "Rope");
    assert_eq!(make().await, Err(NotChanged::Unsure));
    // The player can have made it on the site: it isn't told as ours.
    assert_eq!(make().await, Ok(Done::Found(new.0.to_owned())));
    assert_eq!(count(&api, "CreateSavedCraftPlan"), 1);
}

#[tokio::test]
async fn a_refusal_is_told_in_the_servers_words() {
    let words = "You have 50 saved plans.";
    let (_, changer) = changer([plans(&[OLD]), refusal(words, None)]).await;
    let made = changer.run(SIGN_IN, Wish::Make(target(5)), "Rope").await;
    assert_eq!(made.map_err(NotChanged::words), Err(words.to_owned()));
}

#[tokio::test]
async fn a_plan_deleted_on_the_site_between_the_read_and_the_change_is_gone() {
    let saved = |plan: Value| Respond::With(json!({ "data": { "savedCraftPlan": plan } }));
    let there = || {
        let plan = json!({ "targets": [{ "item": "1", "quantity": 5 }], "choices": [], "sourcing": "MAKE" });
        saved(json!({ "slug": OLD.0, "role": "OWNER", "revision": 1, "plan": plan }))
    };
    let slug = || OLD.0.to_owned();
    let set = Wish::Set {
        slug: slug(),
        target: target(8),
    };
    for wish in [set, Wish::Delete { slug: slug() }] {
        let refused = refusal("This saved plan doesn't exist.", None);
        let (_, changer) = changer([there(), refused, saved(Value::Null)]).await;
        let done = changer.run(SIGN_IN, wish, "Rope").await;
        assert_eq!(done, Err(NotChanged::Gone));
    }
}

#[tokio::test]
async fn a_change_goes_from_the_plan_as_it_is_now_and_keeps_all_else() {
    let saved = |revision: u32, others: u32| {
        let plan = json!({
            "targets": [
                { "item": "1", "quantity": 5, "attempts": null },
                { "item": "cargo:1", "quantity": others, "attempts": null },
            ],
            "region": 7,
            "choices": [{ "item": "3", "source": "MAKE", "recipe": "9" }],
            "sourcing": "MAKE",
            "hourValue": 100,
        });
        let saved = json!({ "slug": OLD.0, "role": "OWNER", "revision": revision, "plan": plan });
        Respond::With(json!({ "data": { "savedCraftPlan": saved } }))
    };
    let (api, changer) = changer([
        saved(1, 2),
        refusal("Changed.", Some("PLAN_CHANGED")),
        saved(2, 3),
        Respond::With(json!({ "data": { "updateSavedCraftPlan": {} } })),
    ])
    .await;
    let slug = OLD.0.to_owned();
    let target = target(8);
    let set = Wish::Set { slug, target };
    assert_eq!(
        changer.run(SIGN_IN, set, "Rope").await,
        Ok(Done::Told(OLD.0.to_owned()))
    );

    let sent = api.asked().pop().unwrap().variables;
    assert_eq!(sent["baseRevision"], 2);
    let plan = &sent["input"]["plan"];
    let of = |at: usize| {
        (
            &plan["targets"][at]["item"],
            &plan["targets"][at]["quantity"],
        )
    };
    assert_eq!(of(0), (&json!("1"), &json!(8)));
    assert_eq!(of(1), (&json!("cargo:1"), &json!(3)));
    assert_eq!(plan["region"], 7);
    assert_eq!(plan["choices"][0]["recipe"], "9");
    assert_eq!(plan["sourcing"], "MAKE");
    assert_eq!(plan["hourValue"], 100);
}
