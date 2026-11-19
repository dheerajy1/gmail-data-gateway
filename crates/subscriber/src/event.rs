use serde::{Deserialize, Serialize, Serializer, ser::SerializeMap};
use serde_json::{Map, Value};
use uuid::Uuid;

// The write and read model procedures an event is processed by
// Every text is borrowed from the payload, so parsing copies no text
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobModels<'a> {
    // Stored procedure of the write model
    pub write_model: &'a str,

    // Stored procedure of the read model
    pub read_model: &'a str,
}

// Azure ids given to the rows of one write-model event, Azure hands them out oldest mail first (D57)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AzureWriteRange {
    // First Azure id inserted
    pub from_id: i32,

    // Last Azure id inserted
    pub to_id: i32,
}

// One mail inside an event, it is serialized again as the input of the stored procedures
// Every text is borrowed from the payload, so a chunk of 100 mails costs no text copies
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct JobRecord<'a> {
    // Gmail message id
    pub id: &'a str,

    // Mail date in India time
    pub date: &'a str,

    // Sender
    pub from: &'a str,

    // Subject
    pub subject: &'a str,

    // Gmail snippet
    pub snippet: &'a str,
}

// The jobs event published by the API and consumed by both stages (SPEC section 6)
// It lives no longer than the payload it was read from, because its texts point into the payload
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobsEvent<'a> {
    // UUIDv7 that follows the chunk through the whole pipeline
    pub correlation_id: &'a str,

    // Procedures that process the records
    #[serde(borrow)]
    pub job: JobModels<'a>,

    // Id of the client that published the event
    pub source_client_id: &'a str,

    // The mails of the chunk, at least one
    #[serde(borrow)]
    pub records: Vec<JobRecord<'a>>,

    // Azure id range, added by the write-model handler for the read-model topic
    #[serde(default)]
    pub azure_write: Option<AzureWriteRange>,
}

// True when the text is a UUID of version 7
pub fn is_uuid_v7(text: &str) -> bool {
    Uuid::parse_str(text).is_ok_and(|uuid| uuid.get_version_num() == 7)
}

// Describes a json shape error without echoing values, so mail content never reaches a log (rule 4)
// Missing fields and unknown variants name only the schema, everything else gets a generic text
pub fn describe_shape(error: &serde_json::Error) -> String {
    let text = error.to_string();

    if text.starts_with("missing field") || text.starts_with("unknown variant") {
        text
    } else {
        "a field has the wrong type or shape".to_string()
    }
}

impl<'a> JobsEvent<'a> {
    // Validates a payload and returns the event, the error never contains mail content
    pub fn parse(payload: &'a Value) -> Result<Self, String> {
        let event = Self::deserialize(payload)
            .map_err(|error| format!("invalid jobs event: {}", describe_shape(&error)))?;

        if !is_uuid_v7(event.correlation_id) {
            return Err("invalid jobs event: correlationId must be a uuid v7".to_string());
        }

        if event.job.write_model.is_empty() || event.job.read_model.is_empty() {
            return Err("invalid jobs event: job models must not be empty".to_string());
        }

        if event.source_client_id.is_empty() {
            return Err("invalid jobs event: sourceClientId must not be empty".to_string());
        }

        if event.records.is_empty() {
            return Err("invalid jobs event: records must not be empty".to_string());
        }

        if event
            .azure_write
            .is_some_and(|range| range.from_id < 1 || range.to_id < range.from_id)
        {
            return Err("invalid jobs event: azureWrite is not a valid id range".to_string());
        }

        let incomplete = event.records.iter().any(|record| {
            record.id.is_empty()
                || record.date.is_empty()
                || record.from.is_empty()
                || record.subject.is_empty()
                || record.snippet.is_empty()
        });

        if incomplete {
            return Err("invalid jobs event: every record field must be filled".to_string());
        }

        Ok(event)
    }
}

// The payload as the next stage receives it: every field as it came, with the Azure id range set or removed
// It only borrows the payload, so writing it into a frame copies no field
pub struct WithAzureWrite<'a> {
    // The fields of the payload
    fields: &'a Map<String, Value>,

    // The range to write, None leaves azureWrite out
    range: Option<AzureWriteRange>,
}

impl Serialize for WithAzureWrite<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // No length is given, because the number of entries depends on the payload
        let mut map = serializer.serialize_map(None)?;

        // An old azureWrite is skipped here, the range of this stage replaces it
        for (name, value) in self.fields {
            if name != "azureWrite" {
                map.serialize_entry(name, value)?;
            }
        }

        if let Some(range) = &self.range {
            map.serialize_entry("azureWrite", range)?;
        }

        map.end()
    }
}

// Lends the payload with the Azure id range set, or without it when there is none
// The payload itself is not changed, so the failure path still publishes it as it came
pub fn with_azure_write(
    payload: &Value,
    range: Option<AzureWriteRange>,
) -> Result<WithAzureWrite<'_>, String> {
    let Some(fields) = payload.as_object() else {
        return Err("invalid jobs event: payload is not an object".to_string());
    };

    Ok(WithAzureWrite { fields, range })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    // A UUIDv7 used by the tests
    const CORRELATION_ID: &str = "0190a3c0-7b1e-7000-8000-000000000001";

    // A valid event payload
    fn valid() -> Value {
        json!({
            "correlationId": CORRELATION_ID,
            "job": { "writeModel": "write-proc", "readModel": "read-proc" },
            "sourceClientId": "source-1",
            "records": [{
                "id": "m1",
                "date": "2026-11-02T15:45:30+05:30",
                "from": "Sender <sender@example.com>",
                "subject": "Subject",
                "snippet": "Snippet",
            }],
        })
    }

    // Parses the payload and returns the error text, panics when it is valid
    fn error_of(payload: &Value) -> String {
        match JobsEvent::parse(payload) {
            Ok(_) => panic!("payload should be invalid"),
            Err(error) => error,
        }
    }

    // A valid payload parses with all its fields
    #[test]
    fn parses_a_valid_event() {
        let payload = valid();

        let Ok(event) = JobsEvent::parse(&payload) else {
            panic!("valid event rejected");
        };

        assert_eq!(event.correlation_id, CORRELATION_ID);
        assert_eq!(event.job.write_model, "write-proc");
        assert_eq!(event.job.read_model, "read-proc");
        assert_eq!(event.source_client_id, "source-1");
        assert_eq!(event.records.len(), 1);
        assert_eq!(event.records[0].id, "m1");
    }

    // The event borrows its texts from the payload, nothing is copied
    #[test]
    fn texts_are_borrowed_from_the_payload() {
        let payload = valid();

        let Ok(event) = JobsEvent::parse(&payload) else {
            panic!("valid event rejected");
        };

        let Some(record_id) = payload["records"][0]["id"].as_str() else {
            panic!("record id missing");
        };

        // The same address and length mean the text is lent, not copied
        assert!(std::ptr::eq(event.records[0].id, record_id));
    }

    // Only UUIDv7 correlation ids are accepted
    #[test]
    fn rejects_a_correlation_id_that_is_not_uuid_v7() {
        let mut payload = valid();
        payload["correlationId"] = json!("550e8400-e29b-41d4-a716-446655440000");

        assert!(error_of(&payload).contains("correlationId"));

        payload["correlationId"] = json!("not-a-uuid");

        assert!(error_of(&payload).contains("correlationId"));
    }

    // Empty model names, source client and records are rejected
    #[test]
    fn rejects_empty_values() {
        let mut payload = valid();
        payload["job"]["writeModel"] = json!("");

        assert!(error_of(&payload).contains("job models"));

        let mut payload = valid();
        payload["job"]["readModel"] = json!("");

        assert!(error_of(&payload).contains("job models"));

        let mut payload = valid();
        payload["sourceClientId"] = json!("");

        assert!(error_of(&payload).contains("sourceClientId"));

        let mut payload = valid();
        payload["records"] = json!([]);

        assert!(error_of(&payload).contains("records"));
    }

    // Every record field must be filled
    #[test]
    fn rejects_a_record_with_an_empty_field() {
        for field in ["id", "date", "from", "subject", "snippet"] {
            let mut payload = valid();
            payload["records"][0][field] = json!("");

            assert!(error_of(&payload).contains("record field"), "field {field}");
        }
    }

    // A missing field is named in the error
    #[test]
    fn names_a_missing_field() {
        let mut payload = valid();

        if let Some(object) = payload.as_object_mut() {
            object.remove("records");
        }

        assert!(error_of(&payload).contains("missing field `records`"));
    }

    // A wrong type gives a generic text and never echoes the value
    #[test]
    fn wrong_type_does_not_echo_the_value() {
        let mut payload = valid();
        payload["records"] = json!("secret-mail-text");

        let error = error_of(&payload);

        assert!(!error.contains("secret-mail-text"));
        assert!(error.contains("wrong type"));
    }

    // The UUIDv7 check accepts v7 and rejects other versions
    #[test]
    fn uuid_v7_check() {
        assert!(is_uuid_v7(CORRELATION_ID));
        assert!(!is_uuid_v7("550e8400-e29b-41d4-a716-446655440000"));
        assert!(!is_uuid_v7(""));
    }

    // The Azure id range is absent on a write-model event
    #[test]
    fn azure_write_is_optional() {
        let payload = valid();

        let Ok(event) = JobsEvent::parse(&payload) else {
            panic!("event should parse");
        };

        assert_eq!(event.azure_write, None);
    }

    // The Azure id range is read with camelCase names
    #[test]
    fn azure_write_is_read() {
        let mut payload = valid();
        payload["azureWrite"] = json!({ "fromId": 295, "toId": 297 });

        let Ok(event) = JobsEvent::parse(&payload) else {
            panic!("event should parse");
        };

        assert_eq!(
            event.azure_write,
            Some(AzureWriteRange {
                from_id: 295,
                to_id: 297
            })
        );
    }

    // A reversed range or an id below 1 is rejected
    #[test]
    fn azure_write_rejects_a_bad_range() {
        let mut reversed = valid();
        reversed["azureWrite"] = json!({ "fromId": 9, "toId": 3 });

        let mut zero = valid();
        zero["azureWrite"] = json!({ "fromId": 0, "toId": 3 });

        assert!(JobsEvent::parse(&reversed).is_err());
        assert!(JobsEvent::parse(&zero).is_err());
    }

    // Turns the lent payload into a Value, so the tests do not depend on the order of the keys
    fn written(view: &WithAzureWrite<'_>) -> Value {
        let Ok(text) = serde_json::to_string(view) else {
            panic!("view should serialize");
        };

        let Ok(value) = serde_json::from_str(&text) else {
            panic!("view should write json");
        };

        value
    }

    // The range is added and the other fields stay
    #[test]
    fn with_azure_write_adds_the_range() {
        let payload = valid();

        let Ok(next) = with_azure_write(
            &payload,
            Some(AzureWriteRange {
                from_id: 1,
                to_id: 5,
            }),
        ) else {
            panic!("range should be added");
        };

        let next = written(&next);

        assert_eq!(next["azureWrite"], json!({ "fromId": 1, "toId": 5 }));
        assert_eq!(next["correlationId"], payload["correlationId"]);
        assert_eq!(next["records"], payload["records"]);
        assert!(payload.get("azureWrite").is_none());
    }

    // Without a range an old azureWrite value is removed
    #[test]
    fn with_azure_write_removes_a_stale_range() {
        let mut payload = valid();
        payload["azureWrite"] = json!({ "fromId": 1, "toId": 5 });

        let Ok(next) = with_azure_write(&payload, None) else {
            panic!("range should be removed");
        };

        assert!(written(&next).get("azureWrite").is_none());

        // The payload that was lent is not changed
        assert!(payload.get("azureWrite").is_some());
    }

    // A new range replaces an old one
    #[test]
    fn with_azure_write_replaces_an_old_range() {
        let mut payload = valid();
        payload["azureWrite"] = json!({ "fromId": 1, "toId": 5 });

        let Ok(next) = with_azure_write(
            &payload,
            Some(AzureWriteRange {
                from_id: 7,
                to_id: 9,
            }),
        ) else {
            panic!("range should be replaced");
        };

        assert_eq!(
            written(&next)["azureWrite"],
            json!({ "fromId": 7, "toId": 9 })
        );
    }

    // A field this subscriber does not know is passed on as it came
    #[test]
    fn with_azure_write_keeps_unknown_fields() {
        let mut payload = valid();
        payload["traceId"] = json!("t-1");

        let Ok(next) = with_azure_write(&payload, None) else {
            panic!("view should be built");
        };

        assert_eq!(written(&next)["traceId"], "t-1");
    }

    // A payload that is not an object is rejected
    #[test]
    fn with_azure_write_rejects_a_non_object() {
        assert!(with_azure_write(&json!([1, 2]), None).is_err());
    }
}
