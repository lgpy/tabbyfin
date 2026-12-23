//! A person's page: the person, their first page of works, and the words for their dates.

use jellyfin::Client;
use jellyfin::models::{BaseItemDto, ItemField};
use tabbyfin_core::person as core_person;
use tabbyfin_i18n::tr;

/// One page of the works shelf: its items, and how many works the person has altogether.
pub type WorksPage = (Vec<BaseItemDto>, u32);

/// What one load returned: the person's data, and whatever part of it failed. The person itself
/// is what makes the page fail; a works-only failure leaves the person and biography up.
pub struct PersonLoad {
    pub person: BaseItemDto,
    pub works: Vec<BaseItemDto>,
    pub works_total: usize,
    pub failures: Vec<jellyfin::Error>,
}

/// The person and what they're in, newest first.
pub async fn load(client: Client, id: String) -> jellyfin::Result<PersonLoad> {
    let person = client.item(
        &id,
        &[ItemField::Overview, ItemField::ProductionLocations, ItemField::Tags],
    );
    let query = core_person::works_query(&id, 0);
    let works = client.items(&query);
    // The person and the first works page settle separately.
    let (person, works) = tokio::join!(person, works);
    let person = person?;
    let mut failures = Vec::new();
    let (works, works_total) = match works {
        Ok(result) => {
            let works = result.items;
            let works_total = core_person::total_of(result.total_record_count, works.len());
            (works, works_total)
        }
        Err(err) => {
            failures.push(err);
            (Vec::new(), 0)
        }
    };
    Ok(PersonLoad {
        person,
        works,
        works_total,
        failures,
    })
}

/// The next page of the person's works, for the shelf's *Show more* tile.
pub async fn works_page(client: Client, id: String, start: usize) -> jellyfin::Result<WorksPage> {
    let result = client.items(&core_person::works_query(&id, start)).await?;
    Ok((result.items, result.total_record_count))
}

/// "Actor · Born 17 August 1943 in New York, USA", as far as the person's item says.
pub fn facts_line(person: &BaseItemDto) -> String {
    let mut facts = vec![tr!("person-actor")];
    if let Some(born) = born(person) {
        facts.push(born);
    }
    facts.join(" · ")
}

/// "Born 17 August 1943 in New York, USA", from the person's birth date and place.
pub fn born(person: &BaseItemDto) -> Option<String> {
    let date = person.premiere_date.as_deref().and_then(date_text);
    let place = person
        .production_locations
        .iter()
        .find(|place| !place.is_empty())
        .map(String::as_str);
    match (date, place) {
        (Some(date), Some(place)) => Some(tr!("person-born-in", date = date, place = place)),
        (Some(date), None) => Some(tr!("person-born", date = date)),
        _ => None,
    }
}

/// `1943-08-17` (as a timestamp, with a `T`) as "17 August 1943", in the interface's language.
pub fn date_text(iso: &str) -> Option<String> {
    let date = iso.split_once('T').map_or(iso, |(date, _)| date);
    let mut parts = date.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    Some(tr!("date-format", day = day, month = month_name(month)?, year = year))
}

/// The month's name in the interface's language.
pub fn month_name(month: u32) -> Option<String> {
    Some(match month {
        1 => tr!("date-january"),
        2 => tr!("date-february"),
        3 => tr!("date-march"),
        4 => tr!("date-april"),
        5 => tr!("date-may"),
        6 => tr!("date-june"),
        7 => tr!("date-july"),
        8 => tr!("date-august"),
        9 => tr!("date-september"),
        10 => tr!("date-october"),
        11 => tr!("date-november"),
        12 => tr!("date-december"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{born, date_text, facts_line};

    fn person(value: serde_json::Value) -> jellyfin::models::BaseItemDto {
        serde_json::from_value(value).expect("a person")
    }

    #[test]
    fn a_birth_date_is_written_out_in_the_interface_language() {
        assert_eq!(date_text("1943-08-17").as_deref(), Some("17 August 1943"));
        assert_eq!(date_text("1943-08-17T00:00:00Z").as_deref(), Some("17 August 1943"));
        assert_eq!(date_text("1943-13-17"), None);
        assert_eq!(date_text("not a date"), None);
    }

    #[test]
    fn the_facts_line_names_the_role_birth_and_place() {
        let with_place = person(serde_json::json!({
            "Id": "p", "Name": "Ada", "Type": "Person",
            "PremiereDate": "1943-08-17T00:00:00Z",
            "ProductionLocations": ["New York, USA"],
        }));
        assert_eq!(facts_line(&with_place), "Actor · Born 17 August 1943 in New York, USA");
        let date_only = person(serde_json::json!({
            "Id": "p", "Name": "Ada", "Type": "Person", "PremiereDate": "1943-08-17",
        }));
        assert_eq!(born(&date_only).as_deref(), Some("Born 17 August 1943"));
        let none = person(serde_json::json!({"Id": "p", "Name": "Ada", "Type": "Person"}));
        assert_eq!(facts_line(&none), "Actor");
        assert_eq!(born(&none), None);
    }
}
