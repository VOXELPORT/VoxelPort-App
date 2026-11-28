//! The public side of the running server: the tunnel, the custom address and the Bedrock port. Behaves as the window
//! app does, with the same files, so what is saved means the same in both.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use voxelport_core::regions;
use voxelport_core::tunnel::{StartParams, Tunnel, TunnelEvent};

const ADDRESS_FILE: &str = "custom-address.json";

/// A supporter's own address, such as `name.voxelport.in`. It exists only on the relay region that gave it out.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CustomAddress {
    pub name: String,
    pub address: String,
    pub region: String,
}

pub fn load_address(data: &Path) -> CustomAddress {
    let saved: Value = std::fs::read_to_string(data.join(ADDRESS_FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let (Some(name), Some(address)) = (saved["name"].as_str().filter(|n| !n.is_empty()), saved["address"].as_str()) else { return CustomAddress::default() };
    let region = saved["region"].as_str().filter(|r| regions::is_region(r)).unwrap_or("in");
    CustomAddress { name: name.into(), address: address.into(), region: region.into() }
}

fn save_address(data: &Path, a: &CustomAddress) -> std::io::Result<()> {
    std::fs::write(data.join(ADDRESS_FILE), json!({ "name": a.name, "address": a.address, "region": a.region }).to_string())
}

/// Something the app has to act on or show, after a tunnel event.
#[derive(Debug, PartialEq, Eq)]
pub enum Signal {
    /// A line for the console.
    Say(String),
    Problem(String),
    /// The relay gave a Bedrock port: the running server may have to restart to advertise it.
    Bedrock { host: String, port: u16 },
    Closed,
}

#[derive(Debug, Clone, Default)]
pub struct Route {
    pub urls: Vec<String>,
    pub host: String,
    pub region: String,
}

/// What a tunnel forwards, besides the Java port.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ports {
    pub java: u16,
    /// The server's local Bedrock (UDP) port, when it takes Bedrock players.
    pub udp: Option<u16>,
    /// True for Geyser, which gets its own public port; a Bedrock Dedicated Server shares the main one.
    pub separate_bedrock: bool,
}

/// `attempt` marks which "make public" a late answer belongs to.
#[derive(Default)]
pub struct Public {
    data: PathBuf,
    pub attempt: u64,
    pub tunnel: Option<Tunnel>,
    events: Option<tokio::sync::mpsc::UnboundedReceiver<TunnelEvent>>,
    route: Route,
    port: Option<u16>,
    pub bedrock_port: Option<u16>,
}

impl Public {
    pub fn new(data: &Path) -> Self {
        Self { data: data.to_path_buf(), ..Default::default() }
    }

    pub fn open(&mut self, route: Route, token: String, ports: Ports) {
        let (tunnel, events) = Tunnel::new();
        tunnel.start(StartParams {
            relay_urls: route.urls.clone(),
            token,
            local_port: ports.java,
            udp_port: ports.udp,
            bedrock_port: if ports.separate_bedrock { ports.udp } else { None },
            client: Some(format!("terminal/{}", env!("CARGO_PKG_VERSION"))),
            ..Default::default()
        });
        self.tunnel = Some(tunnel);
        self.events = Some(events);
        self.route = route;
        (self.port, self.bedrock_port) = (None, None);
    }

    pub fn close(&mut self) {
        self.attempt += 1;
        if let Some(t) = &self.tunnel {
            t.stop();
        }
        (self.port, self.bedrock_port) = (None, None);
    }

    pub async fn event(&mut self) -> Option<TunnelEvent> {
        match &mut self.events {
            Some(rx) => rx.recv().await,
            None => std::future::pending().await,
        }
    }

    /// The address Java players type: the custom one when it belongs to this region.
    pub fn address(&self) -> Option<String> {
        let port = self.port?;
        let custom = load_address(&self.data);
        Some(if !custom.name.is_empty() && custom.region == self.route.region { custom.address } else { format!("{}:{port}", self.route.host) })
    }

    pub fn bedrock_address(&self) -> Option<String> {
        self.bedrock_port.map(|p| format!("{}  port {p}", self.route.host))
    }

    pub fn claim(&self, name: &str) -> Result<(), String> {
        let tunnel = self.tunnel.as_ref().filter(|t| t.is_running()).ok_or("Make a server public first, then pick your address.")?;
        let have = load_address(&self.data);
        if !have.name.is_empty() && have.region != self.route.region {
            return Err(format!("You already have {} on another region's relay.", have.address));
        }
        tunnel.claim_name(name);
        Ok(())
    }

    pub fn release(&self) -> Result<(), String> {
        let tunnel = self.tunnel.as_ref().filter(|t| t.is_running()).ok_or("Make a server public first, then remove your address.")?;
        if load_address(&self.data).region != self.route.region {
            return Err("Your address lives on another region.".into());
        }
        tunnel.release_name();
        Ok(())
    }

    pub fn handle(&mut self, ev: Option<TunnelEvent>) -> Option<Signal> {
        match ev {
            Some(TunnelEvent::Assigned { port, bedrock_port }) => {
                self.port = Some(port);
                self.bedrock_port = bedrock_port;
                bedrock_port.map(|port| Signal::Bedrock { host: self.route.host.clone(), port })
            }
            Some(TunnelEvent::Name { name, address }) => {
                let saved = if name.is_empty() { CustomAddress::default() } else { CustomAddress { name: name.clone(), address: address.clone(), region: self.route.region.clone() } };
                if let Err(e) = save_address(&self.data, &saved) {
                    return Some(Signal::Problem(format!("Couldn't save your address: {e}")));
                }
                Some(Signal::Say(if name.is_empty() { "Your address was removed.".into() } else { format!("Your address is {address}") }))
            }
            Some(TunnelEvent::NameError(e) | TunnelEvent::Error(e)) => Some(Signal::Problem(e)),
            Some(TunnelEvent::UdpError(e)) => Some(Signal::Problem(e)),
            Some(TunnelEvent::Log(line)) => Some(Signal::Say(line)),
            Some(TunnelEvent::Notice { message, .. }) => (!message.is_empty()).then_some(Signal::Say(message)),
            Some(TunnelEvent::Stopped) | None => {
                self.events = None;
                self.tunnel = None;
                (self.port, self.bedrock_port) = (None, None);
                Some(Signal::Closed)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on_region(data: &Path, region: &str) -> Public {
        let mut p = Public::new(data);
        p.route = Route { urls: Vec::new(), host: format!("play-{region}.example"), region: region.into() };
        p.handle(Some(TunnelEvent::Assigned { port: 26001, bedrock_port: Some(26002) }));
        p
    }

    #[test]
    fn a_custom_address_is_saved_and_used_only_on_its_own_region() {
        let data = tempfile::tempdir().unwrap();
        let mut india = on_region(data.path(), "in");
        assert_eq!(india.address().as_deref(), Some("play-in.example:26001"));
        india.handle(Some(TunnelEvent::Name { name: "traz".into(), address: "traz.voxelport.in".into() }));
        assert_eq!(india.address().as_deref(), Some("traz.voxelport.in"));
        assert_eq!(load_address(data.path()), CustomAddress { name: "traz".into(), address: "traz.voxelport.in".into(), region: "in".into() });
        assert_eq!(on_region(data.path(), "eu").address().as_deref(), Some("play-eu.example:26001"), "players could not reach it there");
        india.handle(Some(TunnelEvent::Name { name: String::new(), address: String::new() }));
        assert_eq!(load_address(data.path()), CustomAddress::default());
    }

    #[test]
    fn the_bedrock_port_is_shown_and_reported() {
        let data = tempfile::tempdir().unwrap();
        let mut p = on_region(data.path(), "in");
        assert_eq!(p.bedrock_address().as_deref(), Some("play-in.example  port 26002"));
        assert_eq!(p.handle(Some(TunnelEvent::Assigned { port: 26001, bedrock_port: Some(26003) })), Some(Signal::Bedrock { host: "play-in.example".into(), port: 26003 }));
        assert_eq!(p.handle(Some(TunnelEvent::Stopped)), Some(Signal::Closed));
        assert_eq!(p.address(), None);
    }

    #[test]
    fn an_address_cannot_be_claimed_without_a_connection() {
        let data = tempfile::tempdir().unwrap();
        assert!(Public::new(data.path()).claim("traz").unwrap_err().contains("public first"));
    }
}
