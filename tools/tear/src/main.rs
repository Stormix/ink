mod components;
mod fields;
mod layers;
mod mcp;
mod owner;
mod pages;
mod prototypes;
mod recovery;
mod scenario;
mod support;

use scenario::model;

fn main() -> Result<(), String> {
    if let Some(group) = std::env::args()
        .nth(1)
        .and_then(|s| s.strip_prefix("--mcp=").map(str::to_owned))
    {
        return mcp::bridge(group);
    }
    if std::env::args().nth(1).as_deref() == Some("--checkpoint") {
        return recovery::checkpoint().map_err(|e| e.to_string());
    }
    tear_host::serve_tests(vec![
        Box::new(pages::Collaboration),
        model::<fields::Fields>(),
        model::<layers::Layers>(),
        model::<components::Components>(),
        model::<prototypes::Prototypes>(),
        model::<owner::Board>(),
        model::<recovery::Recovery>(),
        model::<mcp::Clients>(),
    ])
    .map_err(|e| e.to_string())
}
