use std::{
    env,
    net::{IpAddr, Ipv4Addr},
};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bind: IpAddr =
        env::var("JAM_BIND").map_or(Ok(IpAddr::V4(Ipv4Addr::LOCALHOST)), |s| s.parse())?;
    let port: u16 = env::var("PORT").map_or(Ok(8000), |s| s.parse())?;
    let listener = TcpListener::bind((bind, port)).await?;
    println!(
        "Nova Listen Together listening on {}",
        listener.local_addr()?
    );
    nova_party_server::serve_from_env(listener).await
}
