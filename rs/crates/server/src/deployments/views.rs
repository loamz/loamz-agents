//! What the API shows of deployments, and what it takes.

use std::collections::BTreeMap;

use loamz_agents_stores::{Access, Deployment, DeploymentKey, DeploymentUsage, Limits, NewKey};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use super::service::{Allowed, ProposedTool};

/// What an admin let a deployment use: one version of the agent, and of it only what is named.
#[derive(Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = DeploymentAccess)]
pub(super) struct AccessView {
    /// The version that runs.
    version: i64,
    /// Tools it may use; each must be in the version.
    #[serde(default)]
    tools: Vec<String>,
    /// Of `tools`, those that run without asking the customer first.
    #[serde(default)]
    no_ask: Vec<String>,
    /// Knowledge collections it may search, by id.
    #[serde(default)]
    knowledge: Vec<String>,
    /// Skills it may read, by name.
    #[serde(default)]
    skills: Vec<String>,
    /// Parts of connections it may use, such as the catalogs of `loamz-data`, by id.
    #[serde(default)]
    #[schema(value_type = BTreeMap<String, Vec<String>>)]
    connections: BTreeMap<String, Vec<String>>,
}

impl From<AccessView> for Access {
    fn from(view: AccessView) -> Self {
        Self {
            version: view.version,
            tools: view.tools,
            no_ask: view.no_ask,
            knowledge: view.knowledge,
            skills: view.skills,
            connections: view.connections,
        }
    }
}

impl From<Access> for AccessView {
    fn from(access: Access) -> Self {
        Self {
            version: access.version,
            tools: access.tools,
            no_ask: access.no_ask,
            knowledge: access.knowledge,
            skills: access.skills,
            connections: access.connections,
        }
    }
}

/// An approved access, with who approved it.
#[derive(Serialize, ToSchema)]
#[schema(as = ApprovedAccess)]
pub(super) struct ApprovedView {
    #[serde(flatten)]
    access: AccessView,
    approved_by: String,
    approved_ms: i64,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[schema(as = DeploymentLimits)]
pub(super) struct LimitsView {
    /// Tokens a day (UTC); null is no limit of its own. The workspace's budget applies as well.
    tokens_per_day: Option<i64>,
    /// Messages one customer may send in an hour; null is no limit.
    messages_per_user_per_hour: Option<i64>,
}

impl LimitsView {
    pub(super) fn limits(&self) -> Option<Limits> {
        let positive = |limit: Option<i64>| limit.is_none_or(|n| n > 0);
        (positive(self.tokens_per_day) && positive(self.messages_per_user_per_hour)).then_some(
            Limits {
                tokens_per_day: self.tokens_per_day,
                messages_per_user_per_hour: self.messages_per_user_per_hour,
            },
        )
    }
}

/// A key as it is listed: the key itself is shown only when it is made.
#[derive(Serialize, ToSchema)]
#[schema(as = DeploymentKey)]
pub(super) struct KeyView {
    id: String,
    last4: String,
    created_by: String,
    created_ms: i64,
    /// 0 when it was never used. Updated at most once a minute.
    last_used_ms: i64,
}

impl From<DeploymentKey> for KeyView {
    fn from(key: DeploymentKey) -> Self {
        Self {
            id: key.id,
            last4: key.last4,
            created_by: key.created_by,
            created_ms: key.created_ms,
            last_used_ms: key.last_used_ms,
        }
    }
}

/// A key as it is made: the only time `key` is shown.
#[derive(Serialize, ToSchema)]
#[schema(as = NewDeploymentKey)]
pub(super) struct NewKeyView {
    id: String,
    /// Keep it on the app's server; it never goes to a browser.
    key: String,
    last4: String,
    created_ms: i64,
}

impl From<NewKey> for NewKeyView {
    fn from(key: NewKey) -> Self {
        Self {
            id: key.id,
            key: key.key,
            last4: key.last4,
            created_ms: key.created_ms,
        }
    }
}

/// What the caller may do with this deployment, so a screen shows only that.
#[derive(Serialize, ToSchema)]
#[schema(as = DeploymentAllowed)]
#[allow(clippy::struct_excessive_bools)] // Each is one permission, shown to a screen as it is.
pub(super) struct AllowedView {
    change: bool,
    approve: bool,
    limits: bool,
    keys: bool,
    usage: bool,
    delete: bool,
}

impl From<Allowed> for AllowedView {
    fn from(a: Allowed) -> Self {
        Self {
            change: a.change,
            approve: a.approve,
            limits: a.limits,
            keys: a.keys,
            usage: a.usage,
            delete: a.delete,
        }
    }
}

/// A version of an agent put in front of a developer's own customers, through AG-UI.
#[derive(Serialize, ToSchema)]
#[schema(as = Deployment)]
pub(super) struct DeploymentView {
    id: String,
    agent_id: String,
    name: String,
    /// `on` or `off`.
    state: &'static str,
    /// Why it is off: `switched_off`, `access_withdrawn` or `agent_deleted`; null when on or never switched on.
    off_reason: Option<&'static str>,
    /// Where its customers' app talks to it, on this server's address.
    endpoint: String,
    /// Null until an admin approves it; it cannot be switched on before.
    access: Option<ApprovedView>,
    limits: LimitsView,
    keys: Vec<KeyView>,
    made_by: String,
    created_ms: i64,
    updated_ms: i64,
    allowed: AllowedView,
}

impl DeploymentView {
    pub(super) fn new(d: Deployment, keys: Vec<DeploymentKey>, allowed: Allowed) -> Self {
        let access = d.access.map(|access| ApprovedView {
            access: access.into(),
            approved_by: d.approved_by,
            approved_ms: d.approved_ms,
        });
        Self {
            endpoint: format!("/api/v1/ag-ui/{}", d.id),
            id: d.id,
            agent_id: d.agent,
            name: d.name,
            state: if d.on { "on" } else { "off" },
            off_reason: d
                .off_reason
                .filter(|_| !d.on)
                .map(loamz_agents_stores::OffReason::as_str),
            access,
            limits: LimitsView {
                tokens_per_day: d.limits.tokens_per_day,
                messages_per_user_per_hour: d.limits.messages_per_user_per_hour,
            },
            keys: keys.into_iter().map(KeyView::from).collect(),
            made_by: d.made_by,
            created_ms: d.created_ms,
            updated_ms: d.updated_ms,
            allowed: allowed.into(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct DeploymentList {
    /// The newest first.
    pub items: Vec<DeploymentView>,
}

/// One tool of the version, as an admin decides on it.
#[derive(Serialize, ToSchema)]
pub(super) struct ProposedToolView {
    name: String,
    /// Whether this server and workspace can give it now.
    offered: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    why: Option<&'static str>,
    /// Whether it asks the customer before it runs, unless an admin puts it in `no_ask`.
    asks: bool,
}

impl From<ProposedTool> for ProposedToolView {
    fn from(tool: ProposedTool) -> Self {
        Self {
            name: tool.name,
            offered: tool.offered,
            why: tool.why,
            asks: tool.asks,
        }
    }
}

/// What approving a version would allow: everything in it. An admin approves all of it or less.
#[derive(Serialize, ToSchema)]
pub(super) struct AccessProposal {
    pub version: i64,
    pub tools: Vec<ProposedToolView>,
    pub knowledge: Vec<String>,
    pub skills: Vec<String>,
    #[schema(value_type = BTreeMap<String, Vec<String>>)]
    pub connections: BTreeMap<String, Vec<String>>,
}

#[derive(Serialize, ToSchema)]
pub(super) struct DayView {
    /// The day's start, UTC.
    day_ms: i64,
    tokens: i64,
}

#[derive(Serialize, ToSchema)]
pub(super) struct TodayView {
    tokens: i64,
    messages: i64,
    /// Customers who sent a message.
    users: i64,
}

#[derive(Serialize, ToSchema)]
#[schema(as = DeploymentUsage)]
pub(super) struct UsageView {
    /// Since midnight UTC.
    today: TodayView,
    /// The oldest first; days with nothing are left out.
    days: Vec<DayView>,
}

impl From<DeploymentUsage> for UsageView {
    fn from(u: DeploymentUsage) -> Self {
        Self {
            today: TodayView {
                tokens: u.tokens_today,
                messages: u.messages_today,
                users: u.customers_today,
            },
            days: u
                .days
                .into_iter()
                .map(|d| DayView {
                    day_ms: d.day_ms,
                    tokens: d.tokens,
                })
                .collect(),
        }
    }
}

#[derive(Serialize, ToSchema)]
pub(super) struct ErasedCustomer {
    /// How many of their conversations were deleted.
    pub conversations: i64,
}
