pub mod crud;
pub mod config;
pub mod lifecycle;
pub mod storage;

use clap::Subcommand;

#[allow(dead_code)]

#[derive(Debug, Subcommand)]
pub enum AppsCommand {
    #[command(subcommand)]
    Crud(CrudCommand),
    #[command(subcommand)]
    Config(AppConfigCommand),
    #[command(subcommand)]
    Lifecycle(LifecycleCommand),
    #[command(subcommand)]
    Storage(StorageCommand),
}

#[derive(Debug, Subcommand)]
pub enum CrudCommand {
    List {
        #[arg(long)]
        project_id: String,
    },
    Create {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        domain: String,
        #[arg(long)]
        port: u16,
        #[arg(long)]
        image: Option<String>,
        #[arg(long, default_value = "generic-app")]
        service_type: String,
        #[arg(long, default_value = "500m")]
        cpu_limit: String,
        #[arg(long, default_value = "512Mi")]
        memory_limit: String,
        #[arg(long)]
        repo_url: Option<String>,
        #[arg(long)]
        branch: Option<String>,
    },
    Get {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Update {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[arg(long)]
        domain: Option<String>,
        #[arg(long)]
        cpu_limit: Option<String>,
        #[arg(long)]
        memory_limit: Option<String>,
        #[arg(long)]
        image: Option<String>,
        #[arg(long)]
        tag: Option<String>,
    },
    Delete {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum AppConfigCommand {
    Env {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: EnvSubCommand,
    },
    BuildEnv {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: BuildEnvSubCommand,
    },
    Domains {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: DomainsSubCommand,
    },
    AutoDeploy {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[arg(value_enum)]
        state: OnOff,
    },
    CheckDomain {
        #[arg(long)]
        domain: String,
    },
    CheckName {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        name: String,
    },
    WordpressConfig {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: WpConfigSubCommand,
    },
    SftpKeys {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: SftpKeysSubCommand,
    },
}

#[derive(Debug, Subcommand)]
pub enum EnvSubCommand {
    Get,
    Set {
        #[arg(long, num_args = 1..)]
        vars: Vec<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum BuildEnvSubCommand {
    Get,
    Set {
        #[arg(long, num_args = 1..)]
        vars: Vec<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum DomainsSubCommand {
    Add {
        #[arg(long)]
        domain: String,
    },
    Remove {
        #[arg(long)]
        domain: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum WpConfigSubCommand {
    Get,
    Set,
}

#[derive(Debug, Subcommand)]
pub enum SftpKeysSubCommand {
    Get,
    Set {
        #[arg(long, num_args = 1..)]
        public_keys: Vec<String>,
    },
}

#[derive(Debug, clap::ValueEnum, Clone)]
pub enum OnOff {
    On,
    Off,
}

#[derive(Debug, Subcommand)]
pub enum LifecycleCommand {
    Redeploy {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Start {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Stop {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Scale {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[arg(long)]
        replicas: i32,
    },
    Rebuild {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Builds {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: BuildsSubCommand,
    },
    Deployments {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: DeploymentsSubCommand,
    },
    Logs {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Status {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[arg(long)]
        watch: bool,
    },
    Metrics {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[arg(long)]
        watch: bool,
    },
    Pods {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Events {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum BuildsSubCommand {
    List,
    Status {
        #[arg(long)]
        run_name: String,
    },
    Logs {
        #[arg(long)]
        run_name: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum DeploymentsSubCommand {
    List,
    Get {
        #[arg(long)]
        deployment_id: String,
    },
    Rollback {
        #[arg(long)]
        deployment_id: String,
    },
    Logs {
        #[arg(long)]
        deployment_id: String,
        #[arg(long, default_value = "build")]
        kind: String,
        #[arg(long)]
        stream: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum StorageCommand {
    Pvcs {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: PvcsSubCommand,
    },
    Energy {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    VarnishClear {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum PvcsSubCommand {
    List,
    Resize {
        #[arg(long)]
        pvc_name: String,
        #[arg(long)]
        size: String,
    },
}

pub async fn handle(_cmd: AppsCommand) -> crate::error::Result<()> {
    todo!("apps commands not yet implemented")
}
