use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub api_url: String,
    #[serde(default)]
    pub token: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<String>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default = "default_output")]
    pub output: String,
    /// Kratos identity provider URL. If unset, it is discovered from the
    /// backend's /api/auth/config at login time; if the backend reports
    /// none (legacy local mode), login falls back to the backend's own
    /// /api/auth/login — same behavior as paas-frontend-react.
    #[serde(default)]
    pub kratos_url: Option<String>,
}

fn default_output() -> String {
    "json".into()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            api_url: "https://api.rabcloud.com".into(),
            token: None,
            workspace_id: None,
            project_id: None,
            output: "json".into(),
            kratos_url: None,
        }
    }
}

impl Config {
    pub fn load() -> crate::error::Result<Self> {
        confy::load("rabc", "config")
            .map_err(|e| crate::error::Error::Config(format!("failed to load config: {}", e)))
    }

    pub fn save(&self) -> crate::error::Result<()> {
        confy::store("rabc", "config", self)
            .map_err(|e| crate::error::Error::Config(format!("failed to save config: {}", e)))
    }

    pub fn config_path() -> String {
        confy::get_configuration_file_path("rabc", "config")
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| "~/.config/rabc/config.toml".into())
    }
}
