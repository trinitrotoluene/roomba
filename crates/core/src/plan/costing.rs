//! How the site costs a saved plan: what it is asked, and what of its answer the rules go by.

use serde_json::{Map, Value, json};

/// Far more than a plan has.
const MOST_ITEMS: usize = 2_000;

/// What the site told of the plan: its answers as they came, but for the costing (`for_its_luck`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlanRead {
    pub(super) saved: Value,
    pub(super) costing: Value,
}

impl PlanRead {
    pub fn new(saved: Value, costing: Value) -> Self {
        Self { saved, costing }
    }
}

/// What the plan is costed with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum With {
    /// What it counts as there.
    Holdings,
    /// Made from nothing, as how far it is can only be told against that.
    Nothing,
}

/// What the site costs for a saved plan, as its own page asks for it. None: that isn't a plan.
pub fn variables(saved: &Value, has: With) -> Option<Value> {
    let inventories = if has == With::Nothing {
        json!([])
    } else if saved["countHeld"] == true {
        json!([{ "kind": "PLAN", "plan": saved.get("slug")? }])
    } else if is_own(saved) {
        // What is missing can only be told with what is there.
        json!([{ "kind": "MINE" }])
    } else {
        json!([])
    };
    let mut asked = document(saved)?;
    asked
        .as_object_mut()?
        .insert("inventories".to_owned(), inventories);
    Some(json!({ "plan": asked, "compare": [] }))
}

/// All that was saved of what it makes and how, as the site takes it back. None: that isn't a plan.
pub(super) fn document(saved: &Value) -> Option<Value> {
    let plan = saved.get("plan")?;
    let of = |from: &Value, name: &str| from.get(name).filter(|it| !it.is_null()).cloned();
    let with = |from: &Value, names: &[&str]| -> Value {
        let fields = names.iter();
        fields
            .filter_map(|name| Some(((*name).to_owned(), of(from, name)?)))
            .collect::<Map<_, _>>()
            .into()
    };
    let targets = plan.get("targets")?.as_array()?.iter().map(|target| {
        let amount = if of(target, "attempts").is_some() {
            "attempts"
        } else {
            "quantity"
        };
        with(target, &["item", amount])
    });
    let choices = plan.get("choices")?.as_array()?.iter();
    let choices = choices.map(|choice| with(choice, &["item", "source", "recipe"]));
    let mut asked = with(plan, &["region", "hourValue"]);
    let fields = asked.as_object_mut()?;
    fields.insert("version".to_owned(), json!(1));
    fields.insert("targets".to_owned(), targets.collect());
    fields.insert("choices".to_owned(), choices.collect());
    if let Some(sourcing) = of(plan, "sourcing").filter(|it| it != "AUTO") {
        fields.insert("sourcing".to_owned(), sourcing);
    }
    Some(asked)
}

fn is_own(saved: &Value) -> bool {
    saved["role"] == "OWNER"
}

/// How much of an item the plan needs, and how much of that was there.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Need {
    pub(super) item: String,
    pub(super) needed: f64,
    pub(super) had: f64,
    /// The plan has a step for it: it is made, or unpacked.
    pub(super) has_step: bool,
}

/// Keeps, of the three views of a costing, the one for the luck that the plan's owner reckons with: each is large. It goes
/// under `average`, where the screens (`viewOfPlan`) look once the others are none, whatever luck they ask for: they may
/// hold a newer plan against an older costing.
pub fn for_its_luck(saved: &Value, mut costing: Value) -> Value {
    let mut take = |name: &str| costing.get_mut(name).map(Value::take);
    let (typical, unlucky) = (take("typical"), take("unlucky"));
    let of_luck = match saved["luck"].as_str() {
        Some("AVERAGE") => None,
        Some("UNLUCKY") => unlucky,
        _ => typical,
    };
    if let Some(view) = of_luck.filter(|view| !view.is_null())
        && let Some(average) = costing.get_mut("average")
    {
        *average = view;
    }
    costing
}

/// It is a target of so many attempts, which asks for no number.
pub(super) fn is_tried(PlanRead { saved, .. }: &PlanRead, item: &str) -> bool {
    let targets = saved.pointer("/plan/targets").and_then(Value::as_array);
    let mut targets = targets.into_iter().flatten();
    targets.any(|it| it["item"] == item && !it["attempts"].is_null())
}

/// Empty: it can't be understood.
pub(super) fn needs(PlanRead { costing, .. }: &PlanRead) -> Vec<Need> {
    let rows = costing.pointer("/average/rows").and_then(Value::as_array);
    let rows = rows.into_iter().flatten();
    rows.take(MOST_ITEMS)
        .filter_map(|row| {
            let number = |name: &str| row[name].as_f64().unwrap_or(0.0);
            Some(Need {
                item: row["item"].as_str()?.to_owned(),
                needed: number("needed"),
                had: number("fromInventory") + number("fromLeftovers") + number("owned"),
                has_step: !row["step"].is_null(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_is_costed_as_the_sites_page_does() {
        let saved = json!({
            "slug": "Logs000001", "role": "OWNER", "luck": "AVERAGE", "countHeld": true,
            "plan": {
                "targets": [
                    { "item": "1", "quantity": 5, "attempts": null, "__typename": "SavedCraftTarget" },
                    { "item": "2", "quantity": null, "attempts": 3 },
                ],
                "region": null,
                "choices": [{ "item": "3", "source": "MAKE", "recipe": null }],
                "sourcing": "AUTO",
                "hourValue": 3000.0,
            },
        });
        let asked = variables(&saved, With::Holdings).unwrap();
        let plan = json!({
            "version": 1,
            "targets": [{ "item": "1", "quantity": 5 }, { "item": "2", "attempts": 3 }],
            "choices": [{ "item": "3", "source": "MAKE" }],
            "inventories": [{ "kind": "PLAN", "plan": "Logs000001" }],
            "hourValue": 3000.0,
        });
        assert_eq!(asked, json!({ "plan": plan, "compare": [] }));
        let scratch = variables(&saved, With::Nothing).unwrap();
        assert_eq!(scratch["plan"]["inventories"], json!([]));
        assert_eq!(variables(&json!({ "plan": 1 }), With::Nothing), None);
    }

    #[test]
    fn a_costing_keeps_the_view_of_the_plans_luck_where_any_luck_finds_it() {
        let view = |n: i64| json!({ "rows": [{ "item": "1", "needed": n }] });
        let all =
            json!({ "average": view(1), "typical": view(2), "unlucky": view(3), "notices": [] });
        let certain =
            json!({ "average": view(1), "typical": null, "unlucky": null, "notices": [] });
        for (luck, costing, kept) in [
            ("AVERAGE", &all, 1),
            ("TYPICAL", &all, 2),
            ("UNLUCKY", &all, 3),
            // Without a step of chance there is one view.
            ("UNLUCKY", &certain, 1),
        ] {
            let left = for_its_luck(&json!({ "luck": luck }), costing.clone());
            let wanted =
                json!({ "average": view(kept), "typical": null, "unlucky": null, "notices": [] });
            assert_eq!(left, wanted, "{luck}");
        }
    }
}
