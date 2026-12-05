// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Compares two WIT contracts: the released one and the live one.
//!
//! The rules are those of ADR 0026:
//!
//! - R1 an interface of the released package is gone.
//! - R2 a function of an interface that remains is gone or has another
//!   signature (parameter names, order and types, result type).
//! - R3 a named type of an interface that remains is gone or has another
//!   shape (fields, cases and members, in order).
//! - R4 an interface the world exports on both sides has a function the
//!   released one lacks. The host looks up every function of an exported
//!   interface when it loads a gadget, so a gadget built before the new
//!   function stops loading. Growth there is a new export interface.
//! - R5 the world lost an import or an export.
//! - R6 the versions: the packages share one `major.minor`, the live one
//!   is not below the released one, any change of the contract comes with
//!   a higher `major.minor`, and a different major is its own finding.
//!
//! Doc comments are not compared. Types are compared by the name they
//! carry, so a change inside a named type is one R3 finding at that type
//! and not one more at every function that mentions it.

use std::collections::BTreeSet;

use wit_parser::{
    Function, InterfaceId, PackageId, Resolve, Type, TypeDefKind, TypeId, WorldItem, WorldKey,
};

use crate::Finding;

/// The packages whose contract the check guards.
const NAMESPACE: &str = "torchsnap";

/// Compares `current` against `released`. `other_changes` says that the
/// vocabulary or the manifest schema changed, which needs the same version
/// bump as a change of the WIT.
pub fn compare(released: &Resolve, current: &Resolve, other_changes: bool) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (name, released_id) in guarded_packages(released) {
        let Some(current_id) = guarded_packages(current).get(&name).copied() else {
            findings.extend(vanished_package(released, released_id, &name));
            continue;
        };
        compare_package(
            Side {
                resolve: released,
                package: released_id,
            },
            Side {
                resolve: current,
                package: current_id,
            },
            &name,
            &mut findings,
        );
    }
    findings.extend(version_findings(released, current, other_changes));
    findings
}

/// One of the two contracts, with the package under comparison.
#[derive(Clone, Copy)]
struct Side<'a> {
    resolve: &'a Resolve,
    package: PackageId,
}

/// The guarded packages of `resolve` by `namespace:name`.
fn guarded_packages(resolve: &Resolve) -> std::collections::BTreeMap<String, PackageId> {
    resolve
        .packages
        .iter()
        .filter(|(_, package)| package.name.namespace == NAMESPACE)
        .map(|(id, package)| {
            (
                format!("{}:{}", package.name.namespace, package.name.name),
                id,
            )
        })
        .collect()
}

/// A released package that the live contract no longer has: each of its
/// interfaces is gone, and so is every import and export of its worlds.
fn vanished_package(resolve: &Resolve, package: PackageId, name: &str) -> Vec<Finding> {
    let data = &resolve.packages[package];
    let mut findings: Vec<Finding> = data
        .interfaces
        .keys()
        .map(|interface| interface_gone(name, interface))
        .collect();
    for (world_name, world_id) in &data.worlds {
        findings.extend(world_items_gone(resolve, name, world_name, *world_id));
    }
    findings
}

/// Every import and export of a world the live contract no longer has.
fn world_items_gone(
    resolve: &Resolve,
    package: &str,
    world_name: &str,
    world: wit_parser::WorldId,
) -> Vec<Finding> {
    let world = &resolve.worlds[world];
    let mut findings = Vec::new();
    for (direction, items) in [("import", &world.imports), ("export", &world.exports)] {
        for key in items.keys() {
            findings.push(world_item_gone(
                &format!("{package}/world/{world_name}"),
                direction,
                &item_name(resolve, key, package),
            ));
        }
    }
    findings
}

fn world_item_gone(world_path: &str, direction: &str, name: &str) -> Finding {
    Finding::new(
        "R5",
        format!("{world_path}/{direction}/{name}"),
        format!("the world no longer {direction}s `{name}`"),
    )
}

fn interface_gone(package: &str, interface: &str) -> Finding {
    Finding::new(
        "R1",
        format!("{package}/{interface}"),
        format!("interface `{interface}` of `{package}` is gone"),
    )
}

fn compare_package(released: Side, current: Side, package: &str, findings: &mut Vec<Finding>) {
    let released_package = &released.resolve.packages[released.package];
    let current_package = &current.resolve.packages[current.package];
    for (name, released_id) in &released_package.interfaces {
        match current_package.interfaces.get(name) {
            None => findings.push(interface_gone(package, name)),
            Some(current_id) => compare_interface(
                (released.resolve, *released_id),
                (current.resolve, *current_id),
                &format!("{package}/{name}"),
                findings,
            ),
        }
    }
    for (name, released_world) in &released_package.worlds {
        match current_package.worlds.get(name) {
            Some(current_world) => compare_world(
                released,
                current,
                (*released_world, *current_world),
                (package, name),
                findings,
            ),
            None => findings.extend(world_items_gone(
                released.resolve,
                package,
                name,
                *released_world,
            )),
        }
    }
}

// =========================================================
// Interfaces: functions and named types (R2, R3)
// =========================================================

fn compare_interface(
    released: (&Resolve, InterfaceId),
    current: (&Resolve, InterfaceId),
    path: &str,
    findings: &mut Vec<Finding>,
) {
    let released_interface = &released.0.interfaces[released.1];
    let current_interface = &current.0.interfaces[current.1];

    for (name, function) in &released_interface.functions {
        let at = format!("{path}/{name}");
        match current_interface.functions.get(name) {
            None => findings.push(Finding::new("R2", at, format!("function `{name}` is gone"))),
            Some(live) => {
                let (before, after) = (signature(released.0, function), signature(current.0, live));
                if before != after {
                    findings.push(Finding::new(
                        "R2",
                        at,
                        format!("function `{name}` changed from `{before}` to `{after}`"),
                    ));
                }
            }
        }
    }

    for (name, released_type) in &released_interface.types {
        let at = format!("{path}/{name}");
        match current_interface.types.get(name) {
            None => findings.push(Finding::new("R3", at, format!("type `{name}` is gone"))),
            Some(live) => {
                let (before, after) = (shape(released.0, *released_type), shape(current.0, *live));
                if before != after {
                    findings.push(Finding::new(
                        "R3",
                        at,
                        format!("type `{name}` changed from `{before}` to `{after}`"),
                    ));
                }
            }
        }
    }
}

/// A function as `(name: type, ..) -> type`, its kind included so a
/// method that becomes a static function is a change.
fn signature(resolve: &Resolve, function: &Function) -> String {
    let params: Vec<String> = function
        .params
        .iter()
        .map(|param| format!("{}: {}", param.name, type_ref(resolve, &param.ty)))
        .collect();
    let result = function
        .result
        .map(|ty| format!(" -> {}", type_ref(resolve, &ty)))
        .unwrap_or_default();
    format!(
        "{}({}){result}",
        kind_name(resolve, &function.kind),
        params.join(", ")
    )
}

/// The kind of a function, a method's resource by its name: the id of a
/// type moves when another type is declared before it, and a method must
/// not read as changed for that.
fn kind_name(resolve: &Resolve, kind: &wit_parser::FunctionKind) -> String {
    use wit_parser::FunctionKind as K;
    let resource = |id: &TypeId| {
        resolve.types[*id]
            .name
            .clone()
            .unwrap_or_else(|| "<anonymous>".to_owned())
    };
    // Every kind is named here, so a kind a later wit-parser adds fails to
    // compile instead of reading as a Debug text with a type id in it.
    match kind {
        K::Freestanding => "Freestanding".to_owned(),
        K::AsyncFreestanding => "AsyncFreestanding".to_owned(),
        K::Getter => "Getter".to_owned(),
        K::Setter => "Setter".to_owned(),
        K::Method(id) => format!("Method({})", resource(id)),
        K::AsyncMethod(id) => format!("AsyncMethod({})", resource(id)),
        K::Static(id) => format!("Static({})", resource(id)),
        K::AsyncStatic(id) => format!("AsyncStatic({})", resource(id)),
        K::Constructor(id) => format!("Constructor({})", resource(id)),
        K::MethodGetter(id) => format!("MethodGetter({})", resource(id)),
        K::MethodSetter(id) => format!("MethodSetter({})", resource(id)),
        K::StaticGetter(id) => format!("StaticGetter({})", resource(id)),
        K::StaticSetter(id) => format!("StaticSetter({})", resource(id)),
    }
}

/// A type as another type or a function mentions it: by its name when it
/// has one, structurally when it is a `list`, `option`, `result` or
/// `tuple` of something.
fn type_ref(resolve: &Resolve, ty: &Type) -> String {
    let id = match ty {
        Type::Bool => return "bool".into(),
        Type::U8 => return "u8".into(),
        Type::U16 => return "u16".into(),
        Type::U32 => return "u32".into(),
        Type::U64 => return "u64".into(),
        Type::S8 => return "s8".into(),
        Type::S16 => return "s16".into(),
        Type::S32 => return "s32".into(),
        Type::S64 => return "s64".into(),
        Type::F32 => return "f32".into(),
        Type::F64 => return "f64".into(),
        Type::Char => return "char".into(),
        Type::String => return "string".into(),
        Type::ErrorContext => return "error-context".into(),
        Type::Id(id) => *id,
    };
    let definition = &resolve.types[id];
    match &definition.name {
        Some(name) => owned(resolve, definition, name),
        None => anonymous(resolve, &definition.kind),
    }
}

/// A named type with the interface that defines it. Two interfaces may
/// name different types alike, so which one a function or a `use` means is
/// part of the contract.
fn owned(resolve: &Resolve, definition: &wit_parser::TypeDef, name: &str) -> String {
    let wit_parser::TypeOwner::Interface(interface) = definition.owner else {
        return name.to_owned();
    };
    let interface = &resolve.interfaces[interface];
    match (interface.package, &interface.name) {
        (Some(package), Some(interface_name)) => {
            format!("{}/{interface_name}.{name}", package_key(resolve, package))
        }
        _ => name.to_owned(),
    }
}

/// The text of a type that has no name of its own.
fn anonymous(resolve: &Resolve, kind: &TypeDefKind) -> String {
    let optional = |ty: &Option<Type>| match ty {
        Some(ty) => type_ref(resolve, ty),
        None => "_".to_owned(),
    };
    match kind {
        TypeDefKind::List(ty) => format!("list<{}>", type_ref(resolve, ty)),
        TypeDefKind::Option(ty) => format!("option<{}>", type_ref(resolve, ty)),
        TypeDefKind::Result(result) => {
            format!(
                "result<{}, {}>",
                optional(&result.ok),
                optional(&result.err)
            )
        }
        TypeDefKind::Tuple(tuple) => {
            let types: Vec<String> = tuple.types.iter().map(|ty| type_ref(resolve, ty)).collect();
            format!("tuple<{}>", types.join(", "))
        }
        TypeDefKind::Handle(handle) => match handle {
            wit_parser::Handle::Own(id) => format!("own<{}>", type_ref(resolve, &Type::Id(*id))),
            wit_parser::Handle::Borrow(id) => {
                format!("borrow<{}>", type_ref(resolve, &Type::Id(*id)))
            }
        },
        other => shape_of(resolve, other),
    }
}

/// What a named type is made of: the part an R3 finding compares.
fn shape(resolve: &Resolve, id: TypeId) -> String {
    shape_of(resolve, &resolve.types[id].kind)
}

fn shape_of(resolve: &Resolve, kind: &TypeDefKind) -> String {
    let optional = |ty: &Option<Type>| match ty {
        Some(ty) => type_ref(resolve, ty),
        None => "_".to_owned(),
    };
    match kind {
        TypeDefKind::Record(record) => {
            let fields: Vec<String> = record
                .fields
                .iter()
                .map(|field| format!("{}: {}", field.name, type_ref(resolve, &field.ty)))
                .collect();
            format!("record {{{}}}", fields.join(", "))
        }
        TypeDefKind::Variant(variant) => {
            let cases: Vec<String> = variant
                .cases
                .iter()
                .map(|case| match &case.ty {
                    Some(ty) => format!("{}({})", case.name, type_ref(resolve, ty)),
                    None => case.name.clone(),
                })
                .collect();
            format!("variant {{{}}}", cases.join(", "))
        }
        TypeDefKind::Enum(enumeration) => {
            let cases: Vec<&str> = enumeration
                .cases
                .iter()
                .map(|case| case.name.as_str())
                .collect();
            format!("enum {{{}}}", cases.join(", "))
        }
        TypeDefKind::Flags(flags) => {
            let members: Vec<&str> = flags.flags.iter().map(|flag| flag.name.as_str()).collect();
            format!("flags {{{}}}", members.join(", "))
        }
        TypeDefKind::Resource => "resource".to_owned(),
        TypeDefKind::Type(ty) => format!("alias {}", type_ref(resolve, ty)),
        TypeDefKind::Future(ty) => format!("future<{}>", optional(ty)),
        TypeDefKind::Stream(ty) => format!("stream<{}>", optional(ty)),
        TypeDefKind::Map(key, value) => {
            format!(
                "map<{}, {}>",
                type_ref(resolve, key),
                type_ref(resolve, value)
            )
        }
        TypeDefKind::FixedLengthList(ty, length) => {
            format!("list<{}, {length}>", type_ref(resolve, ty))
        }
        TypeDefKind::List(_)
        | TypeDefKind::Option(_)
        | TypeDefKind::Result(_)
        | TypeDefKind::Tuple(_)
        | TypeDefKind::Handle(_) => anonymous(resolve, kind),
        // Debug text carries arena ids, which differ between two
        // contracts, so a kind this match does not know reads as changed.
        other => format!("{other:?}"),
    }
}

// =========================================================
// Worlds: imports, exports and exported interfaces (R4, R5)
// =========================================================

fn compare_world(
    released: Side,
    current: Side,
    worlds: (wit_parser::WorldId, wit_parser::WorldId),
    (package_name, world_name): (&str, &str),
    findings: &mut Vec<Finding>,
) {
    let path = format!("{package_name}/world/{world_name}");
    let released_world = &released.resolve.worlds[worlds.0];
    let current_world = &current.resolve.worlds[worlds.1];

    for (direction, before, after) in [
        ("import", &released_world.imports, &current_world.imports),
        ("export", &released_world.exports, &current_world.exports),
    ] {
        let live: std::collections::BTreeMap<String, &WorldItem> = after
            .iter()
            .map(|(key, item)| (item_name(current.resolve, key, package_name), item))
            .collect();
        for (key, item) in before {
            let name = item_name(released.resolve, key, package_name);
            let Some(live_item) = live.get(&name) else {
                findings.push(world_item_gone(&path, direction, &name));
                continue;
            };
            if direction == "export" {
                added_export_functions(
                    (released.resolve, item),
                    (current.resolve, live_item),
                    &format!("{package_name}/{name}"),
                    findings,
                );
            }
        }
    }
}

/// R4: a function the live exported interface has and the released one
/// lacks.
fn added_export_functions(
    released: (&Resolve, &WorldItem),
    current: (&Resolve, &WorldItem),
    interface_path: &str,
    findings: &mut Vec<Finding>,
) {
    let (WorldItem::Interface { id: before, .. }, WorldItem::Interface { id: after, .. }) =
        (released.1, current.1)
    else {
        return;
    };
    let known: BTreeSet<&String> = released.0.interfaces[*before].functions.keys().collect();
    let added: Vec<&String> = current.0.interfaces[*after]
        .functions
        .keys()
        .filter(|name| !known.contains(name))
        .collect();
    if !added.is_empty() {
        findings.push(Finding::new(
            "R4",
            interface_path.to_owned(),
            format!(
                "the exported interface gained {}; a gadget built before it lacks the export, \
                 so growth belongs in a new export interface",
                added
                    .iter()
                    .map(|name| format!("`{name}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
}

/// The package of `package` as `namespace:name`.
fn package_key(resolve: &Resolve, package: PackageId) -> String {
    let name = &resolve.packages[package].name;
    format!("{}:{}", name.namespace, name.name)
}

/// A world item by the name a finding gives it: the interface name for an
/// interface of the world's own package, `package:interface` for another
/// package's.
fn item_name(resolve: &Resolve, key: &WorldKey, world_package: &str) -> String {
    let WorldKey::Interface(id) = key else {
        return resolve.name_world_key(key);
    };
    let interface = &resolve.interfaces[*id];
    let name = interface.name.clone().unwrap_or_default();
    let package = interface
        .package
        .map(|package| package_key(resolve, package))
        .unwrap_or_default();
    if package == world_package {
        name
    } else {
        format!("{package}:{name}")
    }
}

// =========================================================
// Versions (R6)
// =========================================================

/// The `major.minor` each guarded package of `resolve` carries.
fn versions(resolve: &Resolve) -> std::collections::BTreeMap<String, Option<(u64, u64)>> {
    guarded_packages(resolve)
        .into_iter()
        .map(|(name, id)| {
            let version = resolve.packages[id]
                .name
                .version
                .as_ref()
                .map(|version| (version.major, version.minor));
            (name, version)
        })
        .collect()
}

fn version_findings(released: &Resolve, current: &Resolve, other_changes: bool) -> Vec<Finding> {
    let mut findings = Vec::new();
    let live = versions(current);

    let distinct: BTreeSet<_> = live.values().collect();
    if distinct.len() > 1 {
        for (name, version) in &live {
            findings.push(Finding::new(
                "R6a",
                name.clone(),
                format!("the packages carry different versions; `{name}` has {version:?}"),
            ));
        }
    }

    let before = versions(released);
    for (name, was) in &before {
        let (Some(was), Some(Some(now))) = (was, live.get(name)) else {
            continue;
        };
        if was.0 != now.0 {
            findings.push(Finding::new(
                "R6",
                "major".to_owned(),
                format!("`{name}` moved from major {} to major {}", was.0, now.0),
            ));
            continue;
        }
        if now < was {
            findings.push(Finding::new(
                "R6b",
                name.clone(),
                format!(
                    "`{name}` is at {}.{}, below the released {}.{}",
                    now.0, now.1, was.0, was.1
                ),
            ));
        } else if now == was && (other_changes || content_differs(released, current, name)) {
            findings.push(Finding::new(
                "R6c",
                name.clone(),
                format!(
                    "the contract changed, `{name}` stays at {}.{}; a change needs a higher minor",
                    now.0, now.1
                ),
            ));
        }
    }
    findings
}

/// Whether the normalised content of `package` differs between the two
/// contracts. The version and the doc comments are not part of it.
fn content_differs(released: &Resolve, current: &Resolve, package: &str) -> bool {
    normalised(released, package) != normalised(current, package)
}

/// A canonical text of everything the rules compare in `package`, with
/// interfaces, functions and types in name order.
pub fn normalised(resolve: &Resolve, package: &str) -> String {
    let Some(id) = guarded_packages(resolve).get(package).copied() else {
        return String::new();
    };
    let package_data = &resolve.packages[id];
    let mut out = String::new();
    let mut interfaces: Vec<_> = package_data.interfaces.iter().collect();
    interfaces.sort_by_key(|(name, _)| name.as_str());
    for (name, interface_id) in interfaces {
        out.push_str(&format!("interface {name}\n"));
        let interface = &resolve.interfaces[*interface_id];
        let mut types: Vec<_> = interface.types.iter().collect();
        types.sort_by_key(|(name, _)| name.as_str());
        for (type_name, type_id) in types {
            out.push_str(&format!(
                "  type {type_name} = {}\n",
                shape(resolve, *type_id)
            ));
        }
        let mut functions: Vec<_> = interface.functions.iter().collect();
        functions.sort_by_key(|(name, _)| name.as_str());
        for (function_name, function) in functions {
            out.push_str(&format!(
                "  fn {function_name} = {}\n",
                signature(resolve, function)
            ));
        }
    }
    let mut worlds: Vec<_> = package_data.worlds.iter().collect();
    worlds.sort_by_key(|(name, _)| name.as_str());
    for (name, world_id) in worlds {
        out.push_str(&format!("world {name}\n"));
        let world = &resolve.worlds[*world_id];
        for (direction, items) in [("import", &world.imports), ("export", &world.exports)] {
            let mut names: Vec<String> = items
                .keys()
                .map(|key| item_name(resolve, key, package))
                .collect();
            names.sort();
            for item in names {
                out.push_str(&format!("  {direction} {item}\n"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A resolve over WIT sources, each its own package.
    fn resolve(sources: &[&str]) -> Resolve {
        let mut resolve = Resolve::default();
        for (index, source) in sources.iter().enumerate() {
            resolve
                .push_source(&format!("synthetic-{index}.wit"), source)
                .expect("the synthetic WIT parses");
        }
        resolve
    }

    /// The findings as `rule path` ids, sorted.
    fn ids(findings: &[Finding]) -> Vec<String> {
        let mut ids: Vec<String> = findings.iter().map(Finding::id).collect();
        ids.sort();
        ids
    }

    /// A package `torchsnap:host` at `version` with `body` inside it.
    fn host(version: &str, body: &str) -> String {
        format!("package torchsnap:host@{version};\n{body}")
    }

    /// A package with one interface `things` and the world importing it,
    /// at the released version 0.10.0.
    const THINGS: &str = "
        interface things {
            record item { name: string, size: u32 }
            variant failure { missing, broken(string) }
            enum color { red, green }
            flags rights { read, write }
            resource handle { open: func() -> u32; }
            type alias-of-item = item;
            fetch: func(name: string) -> result<item, failure>;
        }
        world gadget { import things; }
    ";

    fn released() -> Resolve {
        resolve(&[&host("0.10.0", THINGS)])
    }

    /// The live contract at the next minor, with `from` replaced by `to`
    /// in the released text.
    fn bumped(from: &str, to: &str) -> Resolve {
        assert!(THINGS.contains(from), "the released text has `{from}`");
        resolve(&[&host("0.11.0", &THINGS.replace(from, to))])
    }

    fn only(findings: Vec<Finding>, rule: &str) {
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].rule, rule, "{findings:?}");
    }

    // ----- what passes -------------------------------------

    #[test]
    fn an_identical_contract_passes() {
        assert_eq!(compare(&released(), &released(), false), []);
    }

    #[test]
    fn a_doc_comment_change_passes() {
        let live = resolve(&[&host(
            "0.10.0",
            &THINGS.replace("fetch:", "/// Reads one.\n            fetch:"),
        )]);
        assert_eq!(compare(&released(), &live, false), []);
    }

    #[test]
    fn a_new_interface_a_new_type_and_a_new_import_pass_at_a_bumped_minor() {
        let body = THINGS
            .replace("fetch:", "record extra { n: u32 }\n            fetch:")
            .replace(
                "world gadget { import things; }",
                "interface more { ping: func(); }\n        world gadget { import things; import more; }",
            );
        let live = resolve(&[&host("0.11.0", &body)]);
        assert_eq!(compare(&released(), &live, false), []);
    }

    #[test]
    fn a_new_function_in_an_imported_interface_passes() {
        let live = bumped("fetch:", "extra: func();\n            fetch:");
        assert_eq!(compare(&released(), &live, false), []);
    }

    #[test]
    fn a_new_method_on_a_resource_of_an_imported_interface_passes() {
        let live = bumped(
            "open: func() -> u32;",
            "open: func() -> u32; close: func();",
        );
        assert_eq!(compare(&released(), &live, false), []);
    }

    #[test]
    fn a_new_world_export_passes() {
        let live = resolve(&[&host(
            "0.11.0",
            &THINGS.replace(
                "world gadget { import things; }",
                "interface tail { done: func(); }\n        world gadget { import things; export tail; }",
            ),
        )]);
        assert_eq!(compare(&released(), &live, false), []);
    }

    // ----- R1, R2 ------------------------------------------

    #[test]
    fn a_removed_interface_is_one_r1_and_nothing_inside_it() {
        let live = resolve(&[&host("0.11.0", "interface other { ping: func(); }")]);
        let before = resolve(&[&host(
            "0.10.0",
            "interface other { ping: func(); }\n interface gone { a: func(); b: func(); record r { x: u32 } }",
        )]);
        let findings = compare(&before, &live, false);
        assert_eq!(ids(&findings), ["R1 torchsnap:host/gone"]);
    }

    #[test]
    fn a_removed_function_is_r2() {
        let live = bumped("fetch: func(name: string) -> result<item, failure>;", "");
        only(compare(&released(), &live, false), "R2");
    }

    #[test]
    fn a_changed_parameter_type_is_r2() {
        let live = bumped("name: string)", "name: u32)");
        only(compare(&released(), &live, false), "R2");
    }

    #[test]
    fn a_renamed_parameter_is_r2() {
        let live = bumped("fetch: func(name: string)", "fetch: func(title: string)");
        only(compare(&released(), &live, false), "R2");
    }

    #[test]
    fn a_changed_result_type_is_r2() {
        let live = bumped("result<item, failure>", "result<item, string>");
        only(compare(&released(), &live, false), "R2");
    }

    #[test]
    fn a_removed_resource_method_is_r2_at_the_method() {
        let live = bumped(
            "resource handle { open: func() -> u32; }",
            "resource handle {}",
        );
        let findings = compare(&released(), &live, false);
        assert_eq!(
            ids(&findings),
            ["R2 torchsnap:host/things/[method]handle.open"]
        );
    }

    /// A type declared earlier in the interface moves the ids of the
    /// types after it. A method names its resource by that id, so the
    /// signature has to name the resource by its name, or every method
    /// reads as changed when a type is added above its resource.
    #[test]
    fn a_resource_that_gets_another_type_id_leaves_its_methods_unchanged() {
        let live = bumped(
            "resource handle { open: func() -> u32; }",
            "record added { a: u8 }\n resource handle { open: func() -> u32; }",
        );
        let findings = compare(&released(), &live, false);
        assert_eq!(ids(&findings), Vec::<String>::new());
    }

    /// Every kind of function of a resource names it by name, the async
    /// ones included, so a type declared earlier does not make them read as
    /// changed.
    #[test]
    fn every_kind_of_resource_function_survives_a_shifted_type_id() {
        let body = |extra: &str| {
            format!(
                "{extra}\n resource handle {{\n constructor();\n open: async func() -> u32;\n \
                 count: func() -> u32;\n make: static func() -> handle;\n \
                 later: static async func() -> u32;\n }}"
            )
        };
        let released = resolve(&[&host(
            "0.10.0",
            &format!("interface things {{ {} }}", body("")),
        )]);
        let live = resolve(&[&host(
            "0.11.0",
            &format!("interface things {{ {} }}", body("record added { a: u8 }")),
        )]);
        assert_eq!(ids(&compare(&released, &live, false)), Vec::<String>::new());
    }

    // ----- R3 ----------------------------------------------

    #[test]
    fn a_record_field_added_removed_retyped_or_reordered_is_r3() {
        for to in [
            "record item { name: string, size: u32, extra: bool }",
            "record item { name: string }",
            "record item { name: string, size: u64 }",
            "record item { size: u32, name: string }",
        ] {
            let live = bumped("record item { name: string, size: u32 }", to);
            let findings = compare(&released(), &live, false);
            assert_eq!(ids(&findings), ["R3 torchsnap:host/things/item"], "{to}");
        }
    }

    #[test]
    fn a_variant_case_added_or_with_another_payload_is_r3() {
        for to in [
            "variant failure { missing, broken(string), extra }",
            "variant failure { missing, broken(u32) }",
        ] {
            let live = bumped("variant failure { missing, broken(string) }", to);
            let findings = compare(&released(), &live, false);
            assert_eq!(ids(&findings), ["R3 torchsnap:host/things/failure"], "{to}");
        }
    }

    #[test]
    fn an_enum_case_or_a_flags_member_added_is_r3() {
        let live = bumped(
            "enum color { red, green }",
            "enum color { red, green, blue }",
        );
        only(compare(&released(), &live, false), "R3");
        let live = bumped(
            "flags rights { read, write }",
            "flags rights { read, write, admin }",
        );
        only(compare(&released(), &live, false), "R3");
    }

    #[test]
    fn a_renamed_type_and_a_changed_alias_target_are_r3() {
        let live = bumped("item", "entry");
        let findings = compare(&released(), &live, false);
        assert!(
            ids(&findings).contains(&"R3 torchsnap:host/things/item".to_owned()),
            "{findings:?}"
        );
        let live = bumped("type alias-of-item = item;", "type alias-of-item = u32;");
        assert_eq!(
            ids(&compare(&released(), &live, false)),
            ["R3 torchsnap:host/things/alias-of-item"]
        );
    }

    // ----- named types belong to their interface ---------

    /// Two interfaces that both define `item`, and a third that uses the
    /// one of `from`. Which one it uses is part of the contract.
    fn using(version: &str, from: &str) -> Resolve {
        resolve(&[&host(
            version,
            &format!(
                "interface a {{ record item {{ name: string }} }}
                 interface b {{ record item {{ size: u32 }} }}
                 interface c {{ use {from}.{{item}}; take: func(x: item); }}"
            ),
        )])
    }

    #[test]
    fn a_use_that_points_at_another_type_of_the_same_name_is_r3() {
        let findings = compare(&using("0.10.0", "a"), &using("0.11.0", "b"), false);
        assert_eq!(ids(&findings), ["R3 torchsnap:host/c/item"]);
    }

    #[test]
    fn a_use_that_stays_passes() {
        assert_eq!(
            compare(&using("0.10.0", "a"), &using("0.11.0", "a"), false),
            []
        );
    }

    // ----- a world only the release has -------------------

    #[test]
    fn a_world_that_is_gone_loses_each_import_and_export_as_r5() {
        let before = resolve(&[&host(
            "0.10.0",
            "interface a { f: func(); }
             interface b { g: func(); }
             world legacy { import a; export b; }
             world current { import a; }",
        )]);
        let after = resolve(&[&host(
            "0.11.0",
            "interface a { f: func(); }
             interface b { g: func(); }
             world current { import a; }",
        )]);
        assert_eq!(
            ids(&compare(&before, &after, false)),
            [
                "R5 torchsnap:host/world/legacy/export/b",
                "R5 torchsnap:host/world/legacy/import/a",
            ]
        );
    }

    // ----- R4, R5 ------------------------------------------

    /// A package whose world exports `ui`, with `extra` inside it.
    fn exporting(version: &str, extra: &str) -> Resolve {
        resolve(&[&host(
            version,
            &format!("interface ui {{ open: func(); {extra} }}\n world gadget {{ export ui; }}"),
        )])
    }

    #[test]
    fn a_new_function_in_an_exported_interface_is_r4() {
        let findings = compare(
            &exporting("0.10.0", ""),
            &exporting("0.11.0", "close: func();"),
            false,
        );
        assert_eq!(ids(&findings), ["R4 torchsnap:host/ui"]);
    }

    #[test]
    fn a_new_method_on_a_resource_of_an_exported_interface_is_r4() {
        let before = exporting("0.10.0", "resource session { id: func() -> u32; }");
        let after = exporting(
            "0.11.0",
            "resource session { id: func() -> u32; name: func() -> string; }",
        );
        let findings = compare(&before, &after, false);
        assert_eq!(ids(&findings), ["R4 torchsnap:host/ui"]);
    }

    #[test]
    fn a_removed_world_import_is_r5() {
        let live = bumped("world gadget { import things; }", "world gadget { }");
        let findings = compare(&released(), &live, false);
        assert_eq!(
            ids(&findings),
            ["R5 torchsnap:host/world/gadget/import/things"]
        );
    }

    #[test]
    fn a_removed_world_export_is_r5_and_no_r4() {
        let live = resolve(&[&host(
            "0.11.0",
            "interface ui { open: func(); close: func(); }\n world gadget { }",
        )]);
        let findings = compare(&exporting("0.10.0", ""), &live, false);
        assert_eq!(ids(&findings), ["R5 torchsnap:host/world/gadget/export/ui"]);
    }

    #[test]
    fn a_removed_exported_interface_is_one_r1_and_one_r5() {
        let live = resolve(&[&host(
            "0.11.0",
            "interface other { ping: func(); }\n world gadget { }",
        )]);
        let findings = compare(&exporting("0.10.0", ""), &live, false);
        assert_eq!(
            ids(&findings),
            [
                "R1 torchsnap:host/ui",
                "R5 torchsnap:host/world/gadget/export/ui"
            ]
        );
    }

    #[test]
    fn a_vanished_package_is_one_r1_per_interface_and_one_r5_per_world_item() {
        let gadget = "package torchsnap:gadget@0.10.0;
            interface a { f: func(); }
            interface b { g: func(); }
            world gadget { import a; export b; }";
        let before = resolve(&[gadget, &host("0.10.0", THINGS)]);
        let after = resolve(&[&host("0.10.0", THINGS)]);
        assert_eq!(
            ids(&compare(&before, &after, false)),
            [
                "R1 torchsnap:gadget/a",
                "R1 torchsnap:gadget/b",
                "R5 torchsnap:gadget/world/gadget/export/b",
                "R5 torchsnap:gadget/world/gadget/import/a",
            ]
        );
    }

    /// A type whose shape this check does not read in detail still counts
    /// as changed when its content does.
    #[test]
    fn a_change_inside_a_future_a_stream_a_map_or_a_fixed_list_is_r3() {
        for (before, after) in [
            ("future<u32>", "future<u64>"),
            ("stream<u32>", "stream<u64>"),
            ("map<string, u32>", "map<string, u64>"),
            ("list<u32, 4>", "list<u32, 5>"),
            ("future<u32>", "stream<u32>"),
        ] {
            let at = |version: &str, ty: &str| {
                resolve(&[&host(
                    version,
                    &format!("interface t {{ type held = {ty}; }}"),
                )])
            };
            let findings = compare(&at("0.10.0", before), &at("0.11.0", after), false);
            assert_eq!(
                ids(&findings),
                ["R3 torchsnap:host/t/held"],
                "{before} -> {after}"
            );
        }
    }

    #[test]
    fn a_named_list_option_result_or_tuple_is_compared_by_content() {
        let at = |version: &str, element: &str| {
            resolve(&[&host(
                version,
                &format!(
                    "interface t {{ type a = list<{element}>; type b = option<{element}>;
                     type c = result<{element}, string>; type d = tuple<{element}, bool>; }}"
                ),
            )])
        };
        assert_eq!(
            compare(&at("0.10.0", "u32"), &at("0.10.0", "u32"), false),
            []
        );
        let findings = compare(&at("0.10.0", "u32"), &at("0.11.0", "u64"), false);
        assert_eq!(
            ids(&findings),
            [
                "R3 torchsnap:host/t/a",
                "R3 torchsnap:host/t/b",
                "R3 torchsnap:host/t/c",
                "R3 torchsnap:host/t/d",
            ]
        );
    }

    #[test]
    fn a_change_to_or_from_an_error_context_is_r2() {
        let at = |version: &str, ty: &str| {
            resolve(&[&host(
                version,
                &format!("interface t {{ f: func(e: {ty}); }}"),
            )])
        };
        let findings = compare(&at("0.10.0", "error-context"), &at("0.11.0", "u32"), false);
        assert_eq!(ids(&findings), ["R2 torchsnap:host/t/f"]);
    }

    #[test]
    fn an_import_of_another_package_is_named_with_both_parts() {
        let provider = "package torchsnap:gadget@0.10.0;\ninterface types { record t { x: u32 } }";
        let consumer = "package torchsnap:host@0.10.0;\ninterface other { ping: func(); }\nworld gadget { import other; }";
        let before = resolve(&[provider, consumer]);
        let gone =
            "package torchsnap:host@0.11.0;\ninterface other { ping: func(); }\nworld gadget { }";
        let after = resolve(&[
            "package torchsnap:gadget@0.11.0;\ninterface types { record t { x: u32 } }",
            gone,
        ]);
        assert_eq!(
            ids(&compare(&before, &after, false)),
            ["R5 torchsnap:host/world/gadget/import/other"]
        );
    }

    // ----- R6 ----------------------------------------------

    #[test]
    fn an_addition_without_a_minor_bump_is_r6c() {
        let live = resolve(&[&host(
            "0.10.0",
            &THINGS.replace("fetch:", "extra: func();\n            fetch:"),
        )]);
        let findings = compare(&released(), &live, false);
        assert_eq!(ids(&findings), ["R6c torchsnap:host"]);
    }

    #[test]
    fn a_bump_without_a_change_passes() {
        let live = resolve(&[&host("0.11.0", THINGS)]);
        assert_eq!(compare(&released(), &live, false), []);
    }

    #[test]
    fn a_change_elsewhere_needs_the_bump_too() {
        assert_eq!(
            ids(&compare(&released(), &released(), true)),
            ["R6c torchsnap:host"]
        );
    }

    #[test]
    fn a_host_bump_without_a_gadget_bump_is_r6a() {
        let released = resolve(&[
            "package torchsnap:gadget@0.10.0;\ninterface a { f: func(); }",
            &host("0.10.0", THINGS),
        ]);
        let live = resolve(&[
            "package torchsnap:gadget@0.10.0;\ninterface a { f: func(); }",
            &host("0.11.0", THINGS),
        ]);
        let findings = compare(&released, &live, false);
        assert_eq!(
            ids(&findings),
            ["R6a torchsnap:gadget", "R6a torchsnap:host"]
        );
    }

    #[test]
    fn a_lower_version_is_r6b() {
        let live = resolve(&[&host("0.9.0", THINGS)]);
        assert_eq!(
            ids(&compare(&released(), &live, false)),
            ["R6b torchsnap:host"]
        );
    }

    #[test]
    fn a_different_major_is_the_r6_major_finding() {
        let live = resolve(&[&host("1.0.0", THINGS)]);
        assert_eq!(ids(&compare(&released(), &live, false)), ["R6 major"]);
    }
}
