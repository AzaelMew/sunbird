//! Checks a running client through its debug shell: that Sunbird's hooks
//! landed, that its plugins started, and that the client's answers still fit
//! what the harness's Discord plays.
//!
//! It only reads. Nothing it is sent is printed or kept, beyond the names of
//! hooks, plugins and JSON fields.

use std::{
   io::{
      self,
      Read as _,
      Write as _,
   },
   net::TcpStream,
   time::Duration,
};

use serde::Deserialize;

use crate::discord::{
   self,
   Reply,
};

#[derive(Debug, flub::Error)]
pub enum Error {
   #[error("{path}: {source}")]
   Io { path: String, source: io::Error },
   #[error("{path}: the debug shell answered {status}")]
   Status { path: String, status: String },
   #[error("{path}: the debug shell's answer is not the JSON expected")]
   Shape { path: String },
}

/// What a probe found.
#[derive(Default)]
pub struct Report {
   /// What must hold before a build is pinned.
   pub failures: Vec<String>,
   pub notes:    Vec<String>,
}

#[derive(Deserialize)]
struct Patch {
   name:  String,
   error: Option<String>,
}

#[derive(Deserialize)]
struct Health {
   patches: Vec<Patch>,
}

#[derive(Deserialize)]
struct Plugin {
   name:    String,
   enabled: bool,
   error:   Option<String>,
}

/// A command waits up to 30 seconds for the account to sign in.
const WAIT: Duration = Duration::from_secs(40);

/// One request to the debug shell at `shell`, and the body of its answer.
fn ask(shell: &str, token: &str, method: &str, path: &str, body: &str) -> Result<String, Error> {
   let failed = |source| {
      Error::Io {
         path: path.to_owned(),
         source,
      }
   };
   let mut stream = TcpStream::connect(shell).map_err(failed)?;
   stream.set_read_timeout(Some(WAIT)).map_err(failed)?;
   write!(
      stream,
      "{method} {path} HTTP/1.1\r\nHost: {shell}\r\nX-Sunbird-Token: {token}\r\nContent-Type: \
       application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
      body.len()
   )
   .map_err(failed)?;
   let mut answer = Vec::new();
   stream.read_to_end(&mut answer).map_err(failed)?;

   let answer = String::from_utf8_lossy(&answer);
   let (head, body) = answer.split_once("\r\n\r\n").unwrap_or((&answer, ""));
   let status = head.lines().next().unwrap_or_default();
   if status.split(' ').nth(1) != Some("200") {
      return Err(Error::Status {
         path:   path.to_owned(),
         status: status.to_owned(),
      });
   }
   Ok(body.to_owned())
}

/// Probes the client whose debug shell listens at `shell` (`host:port`) and
/// takes `token`.
///
/// # Errors
///
/// When the debug shell cannot be asked, which says nothing about Discord.
pub fn probe(shell: &str, token: &str) -> Result<Report, Error> {
   let mut report = Report::default();
   let shape = |path: &str| {
      Error::Shape {
         path: path.to_owned(),
      }
   };

   let health = ask(shell, token, "GET", "/health", "")?;
   let health = serde_json::from_str::<Health>(&health).map_err(|_| shape("/health"))?;
   report
      .notes
      .push(format!("{} hooks recorded", health.patches.len()));
   for patch in health.patches {
      if let Some(error) = patch.error {
         report
            .failures
            .push(format!("hook {} did not land: {error}", patch.name));
      }
   }

   let plugins = ask(shell, token, "GET", "/plugins", "")?;
   let plugins = serde_json::from_str::<Vec<Plugin>>(&plugins).map_err(|_| shape("/plugins"))?;
   for plugin in plugins.iter().filter(|plugin| plugin.enabled) {
      if let Some(error) = &plugin.error {
         report
            .failures
            .push(format!("plugin {} did not start: {error}", plugin.name));
      }
   }

   let command = |request: &str| ask(shell, token, "POST", "/commands", request);
   let guilds = command(r#"{"type":"list_guilds"}"#)?;
   let muted = if let Some(guild) = discord::first_guild(&guilds) {
      Some(command(&format!(
         r#"{{"type":"guild_mute_settings","guild_id":"{guild}"}}"#
      ))?)
   } else {
      report
         .notes
         .push("guild_mute_settings not checked, the account is in no server".to_owned());
      None
   };
   let unread = command(r#"{"type":"list_unread_channels"}"#)?;
   let answers = [
      (Reply::ListGuilds, "list_guilds", Some(guilds)),
      (
         Reply::ListUnreadChannels,
         "list_unread_channels",
         Some(unread),
      ),
      (Reply::GuildMuteSettings, "guild_mute_settings", muted),
   ];

   for (reply, name, answer) in answers {
      let Some(answer) = answer else { continue };
      match reply.check(&answer) {
         Ok(extra) => {
            for field in extra {
               report.notes.push(format!("{name} also sends {field}"));
            }
         },
         Err(drift) => {
            report
               .failures
               .push(format!("{name} no longer fits: {drift}"));
         },
      }
   }
   Ok(report)
}
