//! English to Chinese translation of text selected in the reader, through
//! Google Translate's public endpoint, falling back to MyMemory.

use std::time::Duration;

use serde_json::Value;

/// The longest selection sent for translation, in characters.
pub const MAX_CHARS: usize = 600;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Translation {
    /// The English that was translated.
    pub source: String,
    /// The Chinese translation.
    pub text: String,
    /// How the English is pronounced, for a single word.
    pub phonetic: Option<String>,
    /// Dictionary meanings of a single word: part of speech, then terms.
    pub meanings: Vec<(String, Vec<String>)>,
}

/// Something that translates English to Chinese. Tests use stand-ins.
pub type Translator = fn(&str) -> Result<Translation, String>;

/// Reads Google Translate's `dj=1` answer.
pub fn parse_google(source: &str, json: &str) -> Option<Translation> {
    let value: Value = serde_json::from_str(json).ok()?;
    let sentences = value.get("sentences")?.as_array()?;
    let text: String = sentences
        .iter()
        .filter_map(|sentence| sentence.get("trans")?.as_str())
        .collect();
    if text.trim().is_empty() {
        return None;
    }
    let phonetic = sentences
        .iter()
        .find_map(|sentence| sentence.get("src_translit")?.as_str())
        .filter(|phonetic| !phonetic.is_empty())
        .map(str::to_owned);
    let meanings = value
        .get("dict")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    let pos = entry.get("pos")?.as_str()?.to_owned();
                    let terms: Vec<String> = entry
                        .get("terms")?
                        .as_array()?
                        .iter()
                        .filter_map(|term| term.as_str().map(str::to_owned))
                        .take(6)
                        .collect();
                    (!terms.is_empty()).then_some((pos, terms))
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Translation {
        source: source.to_owned(),
        text: text.trim().to_owned(),
        phonetic,
        meanings,
    })
}

/// Reads MyMemory's answer.
pub fn parse_mymemory(source: &str, json: &str) -> Option<Translation> {
    let value: Value = serde_json::from_str(json).ok()?;
    let text = value.get("responseData")?.get("translatedText")?.as_str()?;
    if text.trim().is_empty() || value.get("quotaFinished").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    Some(Translation {
        source: source.to_owned(),
        text: text.trim().to_owned(),
        ..Translation::default()
    })
}

fn get(agent: &ureq::Agent, url: &str, query: &[(&str, &str)]) -> Result<String, String> {
    let mut request = agent.get(url);
    for (key, value) in query {
        request = request.query(*key, *value);
    }
    let mut response = request.call().map_err(|error| error.to_string())?;
    response
        .body_mut()
        .read_to_string()
        .map_err(|error| error.to_string())
}

/// Translates English text to simplified Chinese online.
pub fn translate(text: &str) -> Result<Translation, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent("doudizhu-reader")
        .build()
        .into();
    let google = get(
        &agent,
        "https://translate.googleapis.com/translate_a/single",
        &[
            ("client", "gtx"),
            ("sl", "en"),
            ("tl", "zh-CN"),
            ("dt", "t"),
            ("dt", "bd"),
            ("dt", "rm"),
            ("dj", "1"),
            ("q", text),
        ],
    );
    let google_error = match google {
        Ok(json) => match parse_google(text, &json) {
            Some(translation) => return Ok(translation),
            None => "unexpected answer".to_owned(),
        },
        Err(error) => error,
    };
    let mymemory = get(
        &agent,
        "https://api.mymemory.translated.net/get",
        &[("q", text), ("langpair", "en|zh-CN")],
    );
    match mymemory {
        Ok(json) => parse_mymemory(text, &json)
            .ok_or_else(|| format!("Google: {google_error}; MyMemory: unexpected answer")),
        Err(error) => Err(format!("Google: {google_error}; MyMemory: {error}")),
    }
}

/// Tidies a selection for translation: a single word loses the punctuation
/// around it, longer text only what precedes its first word or follows its
/// last sentence mark.
pub fn clean_selection(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = if text.contains(' ') {
        text.trim_start_matches(|c: char| !c.is_alphanumeric())
            .trim_end_matches(|c: char| !c.is_alphanumeric() && !".!?".contains(c))
    } else {
        text.trim_matches(|c: char| !c.is_alphanumeric())
    };
    text.chars().take(MAX_CHARS).collect()
}
