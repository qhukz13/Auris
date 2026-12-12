//! Dev tool: print a raw InnerTube response as JSON (anonymous unless AURIS_DEV_SESSION=1,
//! which uses the stored session). Never commit output produced with a session.
//! cargo run -p auris-core --example dump -- search "query" [params]
//! cargo run -p auris-core --example dump -- browse BROWSE_ID [params]
//! cargo run -p auris-core --example dump -- next VIDEO_ID [PLAYLIST_ID] [params]
use auris_core::{
    innertube::Api,
    store::{Paths, SessionStore},
};

#[tokio::main]
async fn main() -> auris_core::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let paths = Paths::from_env();
    let session = if std::env::var("AURIS_DEV_SESSION").is_ok() {
        SessionStore::new(&paths).load().await?.map(|(s, _)| s)
    } else {
        None
    };
    let api = Api::new(&Paths::under(&std::env::temp_dir().join("auris-dump")), session)?;
    let o = |i: usize| a.get(i).map(String::as_str);
    let v = match a[0].as_str() {
        "search" => api.search(&a[1], o(2)).await?,
        "browse" => api.browse(&a[1], o(2)).await?,
        "next" => api.next(o(1), o(2), o(3)).await?,
        "cont" => api.browse_continuation(&a[1]).await?,
        "player" => api.player(&a[1], None).await?,
        _ => panic!("unknown"),
    };
    println!("{}", serde_json::to_string(&v).unwrap());
    Ok(())
}
