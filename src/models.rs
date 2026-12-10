#![allow(dead_code)]

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserSafe {
    pub id: Uuid,
    pub email: String,
    pub username: String,
    pub created_at: DateTime<Utc>,
}

// ── Auth ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthResponse {
    pub token: String,
    pub user: UserSafe,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegisterRequest {
    pub email: String,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyEmailRequest {
    pub email: String,
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResendVerificationRequest {
    pub email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestPasswordResetRequest {
    pub email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmPasswordResetRequest {
    pub token: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeleteAccountRequest {
    pub current_password: String,
    pub username_confirmation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestEmailChangeRequest {
    pub email: String,
    pub current_password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfirmEmailChangeRequest {
    pub code: String,
}

// ── Workspaces ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceResponse {
    pub id: Uuid,
    pub name: String,
    pub billing_mode: String,
    pub is_restricted: bool,
    pub is_owner: bool,
    pub owner_username: String,
    pub permissions: Vec<String>,
    pub created_at: DateTime<Utc>,
    /// Set when the workspace has been (soft-)deleted; filtered out client-side.
    #[serde(default)]
    pub closed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermissionResponse {
    pub id: Uuid,
    pub key: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceMemberResponse {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub user_id: Uuid,
    pub email: String,
    pub username: String,
    pub is_owner: bool,
    pub status: String,
    pub invited_by: Option<String>,
    pub permissions: Vec<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateWorkspaceRequest {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddWorkspaceMemberRequest {
    pub email_or_username: String,
    #[serde(default)]
    pub permissions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateWorkspaceMemberPermissionsRequest {
    pub permissions: Vec<String>,
}

// ── Projects ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectResponse {
    pub id: Uuid,
    pub workspace_id: Option<Uuid>,
    pub workspace_billing_mode: Option<String>,
    pub name: String,
    pub namespace: String,
    pub created_at: DateTime<Utc>,
    pub app_count: i64,
    pub database_count: i64,
    pub bucket_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateProjectRequest {
    pub name: String,
    pub workspace_id: Uuid,
}

// ── Apps ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ServiceType {
    #[serde(rename = "generic-app")]
    GenericApp,
    #[serde(rename = "wordpress")]
    Wordpress,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvVar {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistryCredentials {
    pub server: String,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistenceConfig {
    pub size: String,
    pub mount_path: String,
    #[serde(default = "default_access_mode")]
    pub access_mode: String,
}

fn default_access_mode() -> String {
    "ReadWriteOnce".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitSourceInput {
    pub repo_url: String,
    pub branch: Option<String>,
    pub root_directory: Option<String>,
    #[serde(default)]
    pub build_vars: Vec<EnvVar>,
    pub installation_id: Option<i64>,
    pub gitlab_connection_id: Option<Uuid>,
    pub gitlab_project_id: Option<i64>,
    pub bitbucket_connection_id: Option<Uuid>,
    #[serde(default)]
    pub auto_deploy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WordPressVariant {
    Single,
    Multi,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WordPressStarter {
    pub wordpress: String,
    pub php: String,
    pub frankenphp: String,
    pub wp_cli: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sqlite_plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub php_extensions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub build_vars: Vec<EnvVar>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PortProtocol {
    Http,
    Tcp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppPort {
    pub name: String,
    pub port: u16,
    pub protocol: PortProtocol,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppDomain {
    pub hostname: String,
    pub port: String,
}

/// Mirrors the backend's flattened `RuntimePatch`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RuntimePatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ports: Option<Vec<AppPort>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub domains: Option<Vec<AppDomain>>,
}

impl RuntimePatch {
    pub fn is_present(&self) -> bool {
        self.command.is_some()
            || self.args.is_some()
            || self.ports.is_some()
            || self.domains.is_some()
    }
}

/// Mirrors the backend's `CreateAppRequest`. `name` comes from the address
/// segment, not the JSON blob. sftp/ssh is deprecated and deliberately absent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateAppRequest {
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub domain: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_domains: Vec<String>,
    #[serde(default = "default_app_port")]
    pub port: u16,
    #[serde(flatten)]
    pub runtime: RuntimePatch,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    pub service_type: ServiceType,
    pub cpu_limit: String,
    pub memory_limit: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env_vars: Vec<EnvVar>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registry_credentials: Option<RegistryCredentials>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub persistence: Option<PersistenceConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_source: Option<GitSourceInput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wordpress_variant: Option<WordPressVariant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wordpress_starter: Option<WordPressStarter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mysql_storage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mysql_cpu_limit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mysql_memory_limit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wordpress_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wordpress_admin_user: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wordpress_admin_password: Option<String>,
    #[serde(default = "default_chart_version")]
    pub chart_version: String,
}

fn default_app_port() -> u16 {
    80
}

fn default_chart_version() -> String {
    "1.0.0".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateAppRequest {
    pub domain: Option<String>,
    pub port: Option<u16>,
    pub image: Option<String>,
    pub tag: Option<String>,
    pub cpu_limit: Option<String>,
    pub memory_limit: Option<String>,
    pub chart_version: Option<String>,
    pub registry_credentials: Option<RegistryCredentials>,
    pub analytics_enabled: Option<bool>,
    pub end_user_optics_enabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateSftpKeysRequest {
    pub public_keys: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScaleAppRequest {
    pub replicas: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResizePvcRequest {
    pub size: String,
}

/// Minimal app listing (id/names only) from the summary endpoints.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSummaryResponse {
    pub id: Uuid,
    pub project_id: Uuid,
    pub name: String,
    pub k3s_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppResponse {
    pub id: Uuid,
    pub name: String,
    pub service_type: String,
    pub source_type: String,
    pub status: String,
    pub domain: String,
    pub port: u16,
    pub image: String,
    pub replicas: i32,
    pub cpu_limit: String,
    pub memory_limit: String,
    pub chart_version: String,
    pub created_at: DateTime<Utc>,
    pub git_source: Option<GitSourceResponse>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppDetailsResponse {
    pub id: Uuid,
    pub name: String,
    pub service_type: String,
    pub source_type: String,
    pub status: String,
    pub domain: String,
    pub port: u16,
    pub image: String,
    pub tag: String,
    pub registry_credentials: Option<RegistryCredentialsResponse>,
    pub replicas: i32,
    pub replicas_ready: i32,
    pub cpu_limit: String,
    pub memory_limit: String,
    pub chart_version: String,
    pub persistence_enabled: bool,
    pub persistence_access_mode: String,
    pub custom_domains: Vec<String>,
    pub uptime: Option<String>,
    pub last_deployed: Option<String>,
    pub analytics_enabled: bool,
    pub end_user_optics_enabled: bool,
    pub created_at: DateTime<Utc>,
    pub git_source: Option<GitSourceResponse>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistryCredentialsResponse {
    pub server: String,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitSourceResponse {
    pub repo_url: String,
    pub branch: String,
    pub root_directory: String,
    pub installation_id: Option<i64>,
    pub auto_deploy: bool,
    pub last_build_sha: Option<String>,
    pub last_build_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppMetrics {
    pub cpu_usage: f64,
    pub memory_usage: f64,
    pub cpu_limit: String,
    pub memory_limit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PvcInfoResponse {
    pub name: String,
    pub capacity: String,
    pub size_requested: String,
    pub storage_class: String,
    pub phase: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppBackupEntry {
    pub id: String,
    pub created_at: String,
    pub size: i64,
    pub status: String,
    pub kind: String,
    pub pvc: String,
    pub volume: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppBackupOperation {
    pub id: Uuid,
    pub kind: String,
    pub status: String,
    pub phase: String,
    pub availability: String,
    pub message: String,
    pub snapshot_name: Option<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppBackupListResponse {
    pub backups: Vec<AppBackupEntry>,
    pub operation: Option<AppBackupOperation>,
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeploymentResponse {
    pub id: Uuid,
    pub component_id: Uuid,
    pub trigger_type: String,
    pub build_job_name: Option<String>,
    pub build_status: String,
    pub image: String,
    pub deploy_status: String,
    pub commit_sha: Option<String>,
    pub branch: Option<String>,
    pub started_at: Option<DateTime<Utc>>,
    pub build_finished_at: Option<DateTime<Utc>>,
    pub deploy_finished_at: Option<DateTime<Utc>>,
}

// ── Databases ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OperationView {
    pub id: Uuid,
    pub kind: String,
    pub status: String,
    pub phase: String,
    pub availability: String,
    pub message: String,
    pub snapshot_name: Option<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseResponse {
    pub id: Uuid,
    pub name: String,
    pub db_type: String,
    pub status: String,
    pub version: Option<String>,
    pub storage_size: String,
    pub chart_version: String,
    pub cpu_limit: String,
    pub memory_limit: String,
    pub created_at: DateTime<Utc>,
    pub operation: Option<OperationView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseDetailsResponse {
    pub id: Uuid,
    pub name: String,
    pub db_type: String,
    pub status: String,
    pub version: Option<String>,
    pub storage_size: String,
    pub chart_version: String,
    pub cpu_limit: String,
    pub memory_limit: String,
    pub host: String,
    pub internal_host: String,
    pub port: i32,
    pub database_name: String,
    pub username: String,
    pub password: String,
    pub connection_string: String,
    pub internal_connection_string: String,
    pub read_host: Option<String>,
    pub read_username: Option<String>,
    pub read_password: Option<String>,
    pub read_connection_string: Option<String>,
    pub internal_read_connection_string: Option<String>,
    pub created_at: DateTime<Utc>,
    pub operation: Option<OperationView>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateDatabaseRequest {
    pub name: String,
    pub db_type: String,
    pub version: String,
    pub storage_size: String,
    #[serde(default)]
    pub cpu_limit: String,
    #[serde(default)]
    pub memory_limit: String,
    #[serde(default)]
    pub instances: Option<i32>,
    #[serde(default = "default_chart_version")]
    pub chart_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateDatabaseRequest {
    pub cpu_limit: Option<String>,
    pub memory_limit: Option<String>,
    pub storage_size: Option<String>,
    pub version: Option<String>,
    pub chart_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreDatabaseBackupRequest {
    #[serde(default)]
    pub keep_current_state_backup: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupEntry {
    pub id: String,
    pub created_at: String,
    pub size: i64,
    pub status: String,
    pub kind: String,
    pub pvc: String,
    pub volume: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupListResponse {
    pub backups: Vec<BackupEntry>,
    pub operation: Option<OperationView>,
    pub limit: usize,
}

// ── Generic ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuccessResponse {
    pub message: String,
}

// ── Buckets ──

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BucketResponse {
    pub id: Uuid,
    pub name: String,
    pub k3s_name: String,
    pub status: String,
    pub bucket_name: String,
    pub website_url: String,
    pub storage_size: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BucketCredentialsResponse {
    pub endpoint: String,
    pub region: String,
    pub bucket_name: String,
    pub access_key_id: String,
    pub secret_access_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PodInfo {
    pub name: String,
    pub phase: String,
    #[serde(default)]
    pub container_statuses: Vec<ContainerStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerStatus {
    pub name: String,
    pub ready: bool,
    pub restart_count: i32,
    pub state: String,
}
