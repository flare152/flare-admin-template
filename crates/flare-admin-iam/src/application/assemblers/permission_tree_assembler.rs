use std::collections::HashMap;

use crate::domain::dto::{PermissionDto, PermissionParentSelectNodeDto, PermissionTreeNodeDto};

pub fn to_permission_tree(rows: Vec<PermissionDto>) -> Vec<PermissionTreeNodeDto> {
    let mut map: HashMap<String, PermissionTreeNodeDto> = HashMap::new();
    for r in rows {
        map.insert(
            r.code.clone(),
            PermissionTreeNodeDto {
                code: r.code,
                name: r.name,
                description: r.description,
                resource_type: r.resource_type,
                parent_code: r.parent_code,
                route_name: r.route_name,
                route_path: r.route_path,
                component_path: r.component_path,
                icon: r.icon,
                sort_order: r.sort_order,
                visible: r.visible,
                api_method: r.api_method,
                api_path: r.api_path,
                api_resources: r.api_resources,
                children: Vec::new(),
            },
        );
    }
    let mut children_by_parent: HashMap<String, Vec<String>> = HashMap::new();
    let mut root_codes: Vec<String> = Vec::new();
    let all_codes: Vec<String> = map.keys().cloned().collect();
    for code in all_codes {
        let parent_code = map
            .get(&code)
            .and_then(|n| n.parent_code.as_deref())
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .map(str::to_string);
        match parent_code {
            Some(parent) if map.contains_key(&parent) => {
                children_by_parent.entry(parent).or_default().push(code);
            }
            _ => root_codes.push(code),
        }
    }
    let sort_codes = |codes: &mut Vec<String>,
                      snapshot: &HashMap<String, PermissionTreeNodeDto>| {
        codes.sort_by(|a, b| {
            let an = snapshot.get(a);
            let bn = snapshot.get(b);
            match (an, bn) {
                (Some(na), Some(nb)) => {
                    if na.sort_order != nb.sort_order {
                        na.sort_order.cmp(&nb.sort_order)
                    } else {
                        na.code.cmp(&nb.code)
                    }
                }
                _ => a.cmp(b),
            }
        });
    };
    sort_codes(&mut root_codes, &map);
    for children in children_by_parent.values_mut() {
        sort_codes(children, &map);
    }

    fn build_tree_node(
        code: &str,
        map: &mut HashMap<String, PermissionTreeNodeDto>,
        children_by_parent: &mut HashMap<String, Vec<String>>,
    ) -> Option<PermissionTreeNodeDto> {
        let mut node = map.remove(code)?;
        let child_codes = children_by_parent.remove(code).unwrap_or_default();
        for child_code in child_codes {
            if let Some(child) = build_tree_node(&child_code, map, children_by_parent) {
                node.children.push(child);
            }
        }
        Some(node)
    }

    fn sort_permission_tree(nodes: &mut [PermissionTreeNodeDto]) {
        nodes.sort_by(|a, b| {
            if a.sort_order != b.sort_order {
                a.sort_order.cmp(&b.sort_order)
            } else {
                a.code.cmp(&b.code)
            }
        });
        for node in nodes.iter_mut() {
            if !node.children.is_empty() {
                sort_permission_tree(&mut node.children);
            }
        }
    }

    let mut roots = Vec::new();
    for code in root_codes {
        if let Some(node) = build_tree_node(&code, &mut map, &mut children_by_parent) {
            roots.push(node);
        }
    }
    sort_permission_tree(&mut roots);
    roots
}

/// 从树中移除指定节点及其子树（用于编辑时不能选自身或后代作父级）
pub fn remove_subtree_by_code(
    mut nodes: Vec<PermissionTreeNodeDto>,
    exclude: &str,
) -> Vec<PermissionTreeNodeDto> {
    nodes.retain(|n| n.code != exclude);
    for n in nodes.iter_mut() {
        n.children = remove_subtree_by_code(std::mem::take(&mut n.children), exclude);
    }
    nodes
}

pub fn permission_tree_to_parent_select(
    nodes: Vec<PermissionTreeNodeDto>,
) -> Vec<PermissionParentSelectNodeDto> {
    nodes
        .into_iter()
        .map(|n| PermissionParentSelectNodeDto {
            key: n.code,
            label: n.name,
            children: if n.children.is_empty() {
                Vec::new()
            } else {
                permission_tree_to_parent_select(n.children)
            },
        })
        .collect()
}
