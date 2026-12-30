// Only index historical recordings explicitly identified as public domain by Commons.
// The search endpoint returns descriptive data. No audio is requested during indexing.
use super::*;
fn entry(p: &Value) -> Option<Value> {
    let info = &p["imageinfo"][0];
    let meta = &info["extmetadata"];
    let field = |k: &str| text(&meta[k]["value"]);
    if field("Copyrighted") != "False"
        || field("License") != "pd"
        || field("LicenseShortName") != "Public domain"
    {
        return None;
    }
    let year = field("DateTimeOriginal").get(..4)?.parse::<u16>().ok()?;
    if !(1877..=1922).contains(&year) {
        return None;
    }
    let id = p["pageid"].as_u64()?;
    let media = &p["videoinfo"][0];
    let seconds = media["duration"].as_f64()?;
    if !(40.0..=1200.0).contains(&seconds) {
        return None;
    }
    let raw = media["derivatives"]
        .as_array()?
        .iter()
        .find(|d| d["type"] == "audio/mpeg")?["src"]
        .as_str()?;
    let url = Url::parse(raw).ok()?;
    if url.scheme() != "https"
        || url.host_str() != Some("upload.wikimedia.org")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.path().starts_with("/wikipedia/commons/transcoded/")
        || !url.path().ends_with(".mp3")
    {
        return None;
    }
    let title = text(&p["title"]).strip_prefix("File:")?.rsplit_once('.')?.0;
    let (artist, name) = title
        .split_once(" - ")
        .or_else(|| title.split_once(" ~ "))
        .unwrap_or(("Historic recording", title));
    Some(
        json!({"id":format!("net-pd-{id}"),"page":id,"publicDomain":true,"remote":true,
        "title":name.chars().take(200).collect::<String>(),"artist":artist.chars().take(200).collect::<String>(),
        "album":format!("Wikimedia Commons · {year}"),"genre":"Historical","duration":seconds.round() as u64,"format":"MP3","src":url.as_str()}),
    )
}
pub(super) fn search(a: &Value) -> Result<Value> {
    let q: String = query(a)?
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || !c.is_ascii() {
                c
            } else {
                ' '
            }
        })
        .collect();
    if q.trim().chars().count() < 3 {
        return Ok(json!({"items":[]}));
    }
    let mut url = Url::parse("https://commons.wikimedia.org/w/api.php").unwrap();
    url.query_pairs_mut().extend_pairs([
        ("action", "query"),
        ("format", "json"),
        ("formatversion", "2"),
        ("generator", "search"),
        (
            "gsrsearch",
            &format!("{q} filetype:audio haslicense:unrestricted"),
        ),
        ("gsrnamespace", "6"),
        ("gsrlimit", "18"),
        ("prop", "imageinfo|videoinfo"),
        ("iiprop", "extmetadata|mime"),
        ("viprop", "size|derivatives"),
    ]);
    let data = parse(send(Request::get(url.as_str()).body(String::new()))?)?;
    if !data["error"].is_null() {
        return Err("Recording archive busy. Try again later.");
    }
    let items: Vec<_> = data["query"]["pages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(entry)
        .collect();
    Ok(json!({"items":items}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requires_historical_date_rights_and_scoped_mp3() {
        let mut p = json!({"pageid":42,"title":"File:Band - Example.ogg","imageinfo":[{"extmetadata":{"Copyrighted":{"value":"False"},"License":{"value":"pd"},"LicenseShortName":{"value":"Public domain"},"DateTimeOriginal":{"value":"1913"}}}],"videoinfo":[{"duration":180,"derivatives":[{"type":"audio/mpeg","src":"https://upload.wikimedia.org/wikipedia/commons/transcoded/ab/sample.ogg.mp3"}]}]});
        assert_eq!(entry(&p).unwrap()["title"], "Example");
        for (k, v) in [
            ("DateTimeOriginal", "2019"),
            ("License", "other"),
            ("Copyrighted", "True"),
        ] {
            let mut bad = p.clone();
            bad["imageinfo"][0]["extmetadata"][k]["value"] = json!(v);
            assert!(entry(&bad).is_none())
        }
        p["videoinfo"][0]["derivatives"][0]["src"] = json!("https://example.org/x.mp3");
        assert!(entry(&p).is_none())
    }
}
