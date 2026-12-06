//! Topological inspection and conservative capping of simple boundary loops.
use crate::TriangleMesh;
use std::collections::{BTreeMap, BTreeSet};

/// Upper bound for automatically capped Poisson boundary loops.
pub const MAX_SOLID_BOUNDARY_LOOP_EDGES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopologyReport {
    pub boundary_edges: usize,
    pub boundary_loops: usize,
    pub non_manifold_edges: usize,
    pub inconsistent_edges: usize,
    pub watertight: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Solidification {
    pub mesh: TriangleMesh,
    pub report: TopologyReport,
    pub filled_loops: usize,
    pub filled_edges: usize,
}

/// Counts undirected edge incidences and verifies opposite winding on shared edges.
pub fn inspect(mesh: &TriangleMesh) -> TopologyReport {
    let mut edges: BTreeMap<(u32, u32), Vec<(u32, u32)>> = BTreeMap::new();
    for face in mesh.triangles() {
        for (a, b) in [(face[0], face[1]), (face[1], face[2]), (face[2], face[0])] {
            edges.entry((a.min(b), a.max(b))).or_default().push((a, b));
        }
    }
    let mut boundary_edges = 0;
    let mut non_manifold_edges = 0;
    let mut inconsistent_edges = 0;
    for uses in edges.values() {
        match uses.as_slice() {
            [_] => boundary_edges += 1,
            [(a, b), (c, d)] if a == d && b == c => {}
            [_, _] => inconsistent_edges += 1,
            _ => non_manifold_edges += 1,
        }
    }
    let loops = boundary_loops(mesh);
    let boundary_loops = loops.as_ref().map_or(0, Vec::len);
    TopologyReport {
        boundary_edges,
        boundary_loops,
        non_manifold_edges,
        inconsistent_edges,
        watertight: boundary_edges == 0 && non_manifold_edges == 0 && inconsistent_edges == 0,
    }
}

/// Caps only simple, consistently wound boundary loops up to max_loop_edges.
/// The original mesh is immutable; a new mesh is returned. This is geometric
/// hole capping, not evidence that hidden surfaces were captured by photography.
pub fn close_boundaries(mesh: &TriangleMesh, max_loop_edges: usize) -> Result<Solidification, &'static str> {
    let initial = inspect(mesh);
    if initial.non_manifold_edges != 0 {
        return Err("malha contém arestas não-manifold");
    }
    if initial.inconsistent_edges != 0 {
        return Err("orientação inconsistente entre faces");
    }
    let loops = boundary_loops(mesh).ok_or("bordas não formam ciclos simples")?;
    if loops.iter().any(|ring| ring.len() < 3 || ring.len() > max_loop_edges) {
        return Err("há abertura sem ciclo simples ou maior que o limite de fechamento");
    }
    let mut positions = mesh.positions().to_vec();
    let mut triangles = mesh.triangles().to_vec();
    let mut filled_edges = 0;
    for ring in &loops {
        let center = ring.iter().fold([0.0; 3], |mut sum, &index| {
            let p = mesh.positions()[index as usize];
            for axis in 0..3 { sum[axis] += p[axis] / ring.len() as f64; }
            sum
        });
        let center_index = u32::try_from(positions.len()).map_err(|_| "índice de vértice excedido")?;
        positions.push(center);
        for i in 0..ring.len() {
            let a = ring[i];
            let b = ring[(i + 1) % ring.len()];
            let pa = positions[a as usize];
            let pb = positions[b as usize];
            let cross = cross(sub(pa, center), sub(pb, center));
            let area2 = dot(cross, cross).sqrt();
            if !area2.is_finite() || area2 <= 1e-12 {
                return Err("fechamento produziria triângulo degenerado");
            }
            // Reverse the existing boundary edge's winding.
            triangles.push([b, a, center_index]);
            filled_edges += 1;
        }
    }
    let solid = TriangleMesh::new(positions, triangles).map_err(|_| "malha fechada inválida")?;
    let report = inspect(&solid);
    if !report.watertight {
        return Err("a malha continuou aberta ou não-manifold após o fechamento");
    }
    Ok(Solidification {
        mesh: solid,
        report,
        filled_loops: loops.len(),
        filled_edges,
    })
}

fn boundary_loops(mesh: &TriangleMesh) -> Option<Vec<Vec<u32>>> {
    let mut edges: BTreeMap<(u32, u32), Vec<(u32, u32)>> = BTreeMap::new();
    for face in mesh.triangles() {
        for (a, b) in [(face[0], face[1]), (face[1], face[2]), (face[2], face[0])] {
            edges.entry((a.min(b), a.max(b))).or_default().push((a, b));
        }
    }
    let mut outgoing = BTreeMap::new();
    let mut incoming = BTreeSet::new();
    let mut boundary_count = 0;
    for uses in edges.values() {
        if uses.len() == 1 {
            let (a, b) = uses[0];
            if outgoing.insert(a, b).is_some() || !incoming.insert(b) {
                return None;
            }
            boundary_count += 1;
        } else if uses.len() > 2 {
            return None;
        }
    }
    if boundary_count == 0 { return Some(Vec::new()); }
    if outgoing.len() != incoming.len() || outgoing.keys().any(|v| !incoming.contains(v)) {
        return None;
    }
    let mut visited = BTreeSet::new();
    let mut loops = Vec::new();
    for &start in outgoing.keys() {
        if visited.contains(&start) { continue; }
        let mut ring = Vec::new();
        let mut current = start;
        loop {
            if !visited.insert(current) {
                if current == start { break; }
                return None;
            }
            ring.push(current);
            current = *outgoing.get(&current)?;
            if current == start { break; }
            if ring.len() > boundary_count { return None; }
        }
        loops.push(ring);
    }
    Some(loops)
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0]-b[0], a[1]-b[1], a[2]-b[2]]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0]*b[0]+a[1]*b[1]+a[2]*b[2]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tetrahedron() -> TriangleMesh {
        TriangleMesh::new(
            vec![[0.,0.,0.],[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]],
            vec![[0,2,1],[0,1,3],[1,2,3],[2,0,3]],
        ).unwrap()
    }

    #[test]
    fn closed_tetrahedron_is_watertight_without_changes() {
        let mesh = tetrahedron();
        let report = inspect(&mesh);
        assert!(report.watertight);
        assert_eq!(report.boundary_edges, 0);
        let result = close_boundaries(&mesh, MAX_SOLID_BOUNDARY_LOOP_EDGES).unwrap();
        assert_eq!(result.filled_loops, 0);
        assert_eq!(result.mesh, mesh);
    }

    #[test]
    fn single_missing_face_is_capped_and_validated() {
        let mut mesh = tetrahedron();
        let mut faces = mesh.triangles().to_vec();
        faces.pop();
        mesh = TriangleMesh::new(mesh.positions().to_vec(), faces).unwrap();
        assert!(!inspect(&mesh).watertight);
        let result = close_boundaries(&mesh, 128).unwrap();
        assert!(result.report.watertight);
        assert_eq!(result.filled_loops, 1);
        assert_eq!(result.filled_edges, 3);
        assert_eq!(result.mesh.triangles().len(), 4);
    }

    #[test]
    fn caps_a_single_174_edge_boundary_loop() {
        const EDGE_COUNT: usize = 174;
        let mut positions = Vec::with_capacity(EDGE_COUNT + 1);
        for i in 0..EDGE_COUNT {
            let angle = std::f64::consts::TAU * i as f64 / EDGE_COUNT as f64;
            positions.push([angle.cos(), angle.sin(), 0.0]);
        }
        let apex = EDGE_COUNT as u32;
        positions.push([0.0, 0.0, 1.0]);

        let mut faces = Vec::with_capacity(EDGE_COUNT);
        for i in 0..EDGE_COUNT {
            let next = ((i + 1) % EDGE_COUNT) as u32;
            faces.push([i as u32, next, apex]);
        }

        let mesh = TriangleMesh::new(positions, faces).unwrap();
        let before = inspect(&mesh);
        assert_eq!(before.boundary_edges, EDGE_COUNT);
        assert_eq!(before.boundary_loops, 1);

        let result = close_boundaries(&mesh, MAX_SOLID_BOUNDARY_LOOP_EDGES).unwrap();
        assert!(result.report.watertight);
        assert_eq!(result.filled_loops, 1);
        assert_eq!(result.filled_edges, EDGE_COUNT);
        assert_eq!(result.mesh.triangles().len(), EDGE_COUNT * 2);
    }

    #[test]
    fn refuses_large_or_non_simple_openings() {
        let mesh = TriangleMesh::new(
            vec![[0.,0.,0.],[1.,0.,0.],[0.,1.,0.]],
            vec![[0,1,2]],
        ).unwrap();
        assert!(close_boundaries(&mesh, 2).is_err());
    }
}
