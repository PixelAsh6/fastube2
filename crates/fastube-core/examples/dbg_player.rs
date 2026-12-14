// Dump the visionOS player response streamingData for a videoId.
fn main() {
    let id = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "O7_hvm34Obo".into());
    match fastube_core::innertube::player(&id) {
        Ok(v) => {
            let sd = &v["streamingData"];
            println!("playability OK");
            println!(
                "hlsManifestUrl: {}",
                sd["hlsManifestUrl"].as_str().unwrap_or("<none>")
            );
            println!(
                "dashManifestUrl: {}",
                sd["dashManifestUrl"].as_str().unwrap_or("<none>")
            );
            if let Some(fmts) = sd["adaptiveFormats"].as_array() {
                println!("adaptiveFormats: {} entries", fmts.len());
                for f in fmts {
                    println!(
                        "  itag={} mime={} url={} cipher={}",
                        f["itag"],
                        f["mimeType"].as_str().unwrap_or("?"),
                        if f["url"].is_string() { "yes" } else { "no" },
                        if f["signatureCipher"].is_string() || f["cipher"].is_string() {
                            "yes"
                        } else {
                            "no"
                        }
                    );
                }
            }
            println!(
                "title: {}",
                v.pointer("/videoDetails/title")
                    .and_then(|t| t.as_str())
                    .unwrap_or("?")
            );
            if let Some(fmts) = sd["adaptiveFormats"].as_array() {
                for f in fmts {
                    if f["itag"].as_i64() == Some(140) {
                        println!("URL140={}", f["url"].as_str().unwrap_or(""));
                    }
                }
            }
        }
        Err(e) => println!("ERR: {e}"),
    }
}
