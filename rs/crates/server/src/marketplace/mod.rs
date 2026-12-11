//! The marketplace: what Loamz ships (skills, tools, connectors, agent templates, plugins) as a read-only catalog, and what each person
//! has switched on from it, with the choice (allow, ask, block) for each group of an item's abilities. Reading may start as allowed;
//! writing and deleting never do unless the person says so. The catalog is data in `catalog/marketplace.json`, so a listing is added
//! by editing that file, not code.

mod api;
mod catalog;
mod switched;

pub use api::{Doc, routes};
pub(crate) use switched::switched_on;
