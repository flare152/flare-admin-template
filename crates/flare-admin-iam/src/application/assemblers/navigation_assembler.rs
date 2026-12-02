use std::collections::{HashMap, HashSet};

use crate::domain::dto::{AdminMenuNodeDto, AdminNavigationDto, PermissionDto};

pub fn bootstrap_navigation_permission() -> PermissionDto {
    PermissionDto {
        code: "admin:rbac:tenants".to_string(),
        name: "租户管理".to_string(),
        description: Some("无租户时的自举入口".to_string()),
        resource_type: "menu".to_string(),
        parent_code: None,
        route_name: Some("rbac-tenants".to_string()),
        route_path: Some("/rbac/tenants".to_string()),
        component_path: Some("views/rbac/TenantsView.vue".to_string()),
        icon: Some("tenant".to_string()),
        sort_order: 0,
        visible: true,
        api_method: None,
        api_path: None,
        api_resources: Vec::new(),
    }
}

/// 仅输出 `permission_codes` 中存在的菜单节点；纯分组无子且无路由的节点会剪掉。
pub fn build_navigation(permission_resources: Vec<PermissionDto>) -> AdminNavigationDto {
    let mut permission_codes: Vec<String> = permission_resources
        .iter()
        .map(|p| p.code.clone())
        .collect();
    permission_codes.sort();
    permission_codes.dedup();
    let code_set: HashSet<String> = permission_codes.iter().cloned().collect();

    #[derive(Clone)]
    struct MenuRaw {
        key: String,
        label: String,
        parent_code: Option<String>,
        route_name: Option<String>,
        route_path: Option<String>,
        component_path: Option<String>,
        icon: Option<String>,
        sort_order: i32,
    }

    let mut menus: Vec<MenuRaw> = Vec::new();
    for p in &permission_resources {
        if !code_set.contains(&p.code) {
            continue;
        }
        match p.resource_type.as_str() {
            "menu" | "menu_group" => {
                if p.visible {
                    menus.push(MenuRaw {
                        key: p.code.clone(),
                        label: p.name.clone(),
                        parent_code: p.parent_code.clone(),
                        route_name: p.route_name.clone(),
                        route_path: p.route_path.clone(),
                        component_path: p.component_path.clone(),
                        icon: p.icon.clone(),
                        sort_order: p.sort_order,
                    });
                }
            }
            _ => {}
        }
    }

    menus.sort_by_key(|m| m.sort_order);
    let menu_map: HashMap<String, MenuRaw> =
        menus.iter().cloned().map(|m| (m.key.clone(), m)).collect();
    let mut by_parent: HashMap<Option<String>, Vec<String>> = HashMap::new();
    for m in &menus {
        by_parent
            .entry(m.parent_code.clone())
            .or_default()
            .push(m.key.clone());
    }

    fn build_node(
        key: &str,
        menu_map: &HashMap<String, MenuRaw>,
        by_parent: &HashMap<Option<String>, Vec<String>>,
        code_set: &HashSet<String>,
    ) -> Option<AdminMenuNodeDto> {
        if !code_set.contains(key) {
            return None;
        }
        let m = menu_map.get(key)?;
        let mut children = Vec::new();
        if let Some(keys) = by_parent.get(&Some(m.key.clone())) {
            for ck in keys {
                if let Some(cn) = build_node(ck, menu_map, by_parent, code_set) {
                    children.push(cn);
                }
            }
        }
        Some(AdminMenuNodeDto {
            key: m.key.clone(),
            label: m.label.clone(),
            route_name: m.route_name.clone(),
            route_path: m.route_path.clone(),
            component_path: m.component_path.clone(),
            icon: m.icon.clone(),
            children,
        })
    }

    let mut roots: Vec<AdminMenuNodeDto> = Vec::new();
    if let Some(keys) = by_parent.get(&None) {
        for k in keys {
            if let Some(node) = build_node(k, &menu_map, &by_parent, &code_set) {
                roots.push(node);
            }
        }
    }

    roots = prune_menu_tree(roots);

    fn first_route(nodes: &[AdminMenuNodeDto]) -> Option<String> {
        for n in nodes {
            if let Some(r) = &n.route_name
                && !r.trim().is_empty()
            {
                return Some(r.clone());
            }
            if let Some(r) = first_route(&n.children) {
                return Some(r);
            }
        }
        None
    }

    let home_route_name = first_route(&roots).unwrap_or_else(|| {
        if code_set.contains("admin:rbac:tenants") {
            "rbac-tenants".to_string()
        } else {
            "settings".to_string()
        }
    });

    AdminNavigationDto {
        menus: roots,
        permission_codes,
        home_route_name,
    }
}

fn prune_menu_tree(nodes: Vec<AdminMenuNodeDto>) -> Vec<AdminMenuNodeDto> {
    nodes
        .into_iter()
        .filter_map(|mut n| {
            n.children = prune_menu_tree(n.children);
            let has_route = n
                .route_name
                .as_ref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
            if !n.children.is_empty() || has_route {
                Some(n)
            } else {
                None
            }
        })
        .collect()
}
