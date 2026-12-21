//! Straight-edge treatments on convex, planar solids.
use glam::DVec3;

use crate::brep::{PolyFace, Polys};
use crate::error::FaceEditError;

/// Clip a convex solid at a plane joining points offset by `distance` along the two
/// faces adjacent to edge a-b. The new cap is the planar chamfer face.
pub fn chamfer(polys: &mut Polys, a: DVec3, b: DVec3, distance: f64) -> Result<(), FaceEditError> {
    if !distance.is_finite() || distance <= crate::tolerance::POINT_MERGE
        || !a.is_finite() || !b.is_finite()
        || a.length() > 10_000.0 || b.length() > 10_000.0
    {
        return Err(FaceEditError::Degenerate);
    }
    let edge = b - a;
    let length = edge.length();
    if length <= crate::tolerance::POINT_MERGE {
        return Err(FaceEditError::Degenerate);
    }
    let axis = edge / length;

    // This first implementation deliberately supports convex solids without face holes.
    if polys.faces.is_empty() || polys.faces.iter().any(|f| !f.holes.is_empty()) {
        return Err(FaceEditError::TooClose);
    }
    let tol = crate::tolerance::PLANARITY;
    for (fi, _) in polys.faces.iter().enumerate() {
        let plane = polys.plane(fi).ok_or(FaceEditError::Degenerate)?;
        if polys.points.iter().any(|p| plane.signed_distance(*p) > tol) {
            return Err(FaceEditError::TooClose);
        }
    }

    let mut adjacent = Vec::new();
    for (fi, f) in polys.faces.iter().enumerate() {
        for k in 0..f.outer.len() {
            let i = f.outer[k];
            let j = f.outer[(k + 1) % f.outer.len()];
            let p = polys.points[i];
            let q = polys.points[j];
            if (p.distance(a) <= tol && q.distance(b) <= tol)
                || (p.distance(b) <= tol && q.distance(a) <= tol)
            {
                let plane = polys.plane(fi).ok_or(FaceEditError::Degenerate)?;
                let dir = if p.distance(a) <= tol { axis } else { -axis };
                let inward = plane.normal.cross(dir).normalize_or_zero();
                if inward.length_squared() < 0.99 {
                    return Err(FaceEditError::Degenerate);
                }
                adjacent.push((fi, inward));
            }
        }
    }
    if adjacent.len() != 2 || adjacent[0].0 == adjacent[1].0 {
        return Err(FaceEditError::NoSuchEdge);
    }

    let p1 = a + adjacent[0].1 * distance;
    let p2 = a + adjacent[1].1 * distance;
    let mut normal = (p2 - p1).cross(axis).normalize_or_zero();
    if normal.length_squared() < 0.99 {
        return Err(FaceEditError::Degenerate);
    }
    let centroid = polys.points.iter().copied().fold(DVec3::ZERO, |s, p| s + p)
        / polys.points.len() as f64;
    let keep_positive = normal.dot(centroid - p1) > 0.0;
    let keep_sign = if keep_positive { 1.0 } else { -1.0 };
    let outward = -normal * keep_sign;

    let old_points = polys.points.clone();
    let old_faces = polys.faces.clone();
    let old_user_edges = polys.user_edges.clone();
    let mut result = Polys::default();
    let mut old_to_new = vec![None; old_points.len()];
    let mut cap_points: Vec<DVec3> = Vec::new();

    let add_old = |idx: usize, result: &mut Polys, map: &mut Vec<Option<usize>>| -> usize {
        if let Some(n) = map[idx] { return n; }
        let n = result.points.len();
        result.points.push(old_points[idx]);
        map[idx] = Some(n);
        n
    };
    let add_intersection = |p: DVec3, result: &mut Polys, map: &mut Vec<Option<usize>>| -> usize {
        // Intersections are encountered while faces are traversed, so the matching
        // original corner may not have been copied into result.points yet. Resolve
        // against the complete source vertex set first; otherwise a later add_old()
        // can insert the same geometric vertex under a second index and make a face
        // loop repeat a vertex when the B-rep is rebuilt.
        if let Some(old) = old_points.iter().position(|q| q.distance(p) <= crate::tolerance::POINT_MERGE) {
            return add_old(old, result, map);
        }
        if let Some(i) = result.points.iter().position(|q| q.distance(p) <= crate::tolerance::POINT_MERGE) {
            i
        } else {
            let i = result.points.len();
            result.points.push(p);
            i
        }
    };

    for (fi, face) in old_faces.iter().enumerate() {
        let mut clipped: Vec<(usize, Option<DVec3>)> = Vec::new();
        let ring = &face.outer;
        for k in 0..ring.len() {
            let ia = ring[k];
            let ib = ring[(k + 1) % ring.len()];
            let pa = old_points[ia];
            let pb = old_points[ib];
            let da = keep_sign * normal.dot(pa - p1);
            let db = keep_sign * normal.dot(pb - p1);
            let ina = da >= -tol;
            let inb = db >= -tol;
            if ina && inb {
                clipped.push((ib, None));
            } else if ina && !inb {
                let t = (da / (da - db)).clamp(0.0, 1.0);
                let x = pa.lerp(pb, t);
                // A cut that passes within the kernel's merge distance of an existing
                // corner must use that corner, not create a second vertex beside it.
                // Otherwise the rebuilt B-rep contains a sub-merge edge at the meeting
                // of two sequential chamfers and correctly refuses the solid.
                if x.distance(pa) <= crate::tolerance::POINT_MERGE {
                    cap_points.push(pa);
                    clipped.push((ia, None));
                } else {
                    clipped.push((usize::MAX, Some(x)));
                }
            } else if !ina && inb {
                let t = (da / (da - db)).clamp(0.0, 1.0);
                let x = pa.lerp(pb, t);
                if x.distance(pb) <= crate::tolerance::POINT_MERGE {
                    cap_points.push(pb);
                    clipped.push((ib, None));
                } else {
                    clipped.push((usize::MAX, Some(x)));
                }
                clipped.push((ib, None));
            }
        }
        let mut ring_out = Vec::new();
        for (idx, point) in clipped {
            let n = if let Some(p) = point {
                cap_points.push(p);
                add_intersection(p, &mut result, &mut old_to_new)
            } else {
                add_old(idx, &mut result, &mut old_to_new)
            };
            if ring_out.last() != Some(&n) { ring_out.push(n); }
        }
        if ring_out.len() > 1 && ring_out.first() == ring_out.last() { ring_out.pop(); }
        ring_out.dedup();
        // A clipping plane that passes within POINT_MERGE of two corners can collapse
        // the short boundary between them. The intersection registry then correctly
        // maps both occurrences to one vertex, but that would pinch this face loop.
        // Refuse it as a geometric clearance issue before Brep::build reports a
        // repeated-vertex topology error.
        if ring_out.iter().copied().collect::<std::collections::BTreeSet<_>>().len()
            != ring_out.len()
        {
            return Err(FaceEditError::TooClose);
        }
        if ring_out.len() >= 3 {
            let mut f = face.clone();
            f.outer = ring_out;
            result.faces.push(f);
        } else if ring_out.len() == 2 {
            // A face tangent to the cut contributes no area and is omitted.
            let _ = fi;
        }
    }

    let sort_centre = cap_points.iter().copied().fold(DVec3::ZERO, |s, p| s + p)
        / cap_points.len().max(1) as f64;
    let u = if outward.x.abs() < 0.8 { outward.cross(DVec3::X).normalize() }
        else { outward.cross(DVec3::Y).normalize() };
    let v = outward.cross(u);
    cap_points.sort_by(|x, y| {
        let ax = (*x - sort_centre).dot(v).atan2((*x - sort_centre).dot(u));
        let ay = (*y - sort_centre).dot(v).atan2((*y - sort_centre).dot(u));
        ax.total_cmp(&ay)
    });
    cap_points.dedup_by(|x, y| x.distance(*y) <= crate::tolerance::POINT_MERGE);
    if cap_points.len() < 3 { return Err(FaceEditError::TooClose); }
    let cap_centre = cap_points.iter().copied().fold(DVec3::ZERO, |s, p| s + p)
        / cap_points.len() as f64;
    let mut cap_ring: Vec<usize> = cap_points.iter().map(|p| add_intersection(*p, &mut result, &mut old_to_new)).collect();
    if cap_ring.iter().copied().collect::<std::collections::BTreeSet<_>>().len()
        != cap_ring.len()
    {
        return Err(FaceEditError::TooClose);
    }
    let area_normal = (0..cap_ring.len()).fold(DVec3::ZERO, |s, k| {
        let p = result.points[cap_ring[k]] - cap_centre;
        let q = result.points[cap_ring[(k + 1) % cap_ring.len()]] - cap_centre;
        s + p.cross(q)
    });
    if area_normal.dot(outward) < 0.0 { cap_ring.reverse(); }
    result.faces.push(PolyFace::new(cap_ring, Vec::new()));

    for (x, y) in old_user_edges {
        if let (Some(i), Some(j)) = (old_to_new[x], old_to_new[y]) {
            if result.faces.iter().any(|f| f.outer.windows(2).any(|w| w == [i, j] || w == [j, i])) {
                result.user_edges.insert(Polys::key(i, j));
            }
        }
    }
    result.compact();
    *polys = result;
    Ok(())
}


/// Replace a convex straight edge with a faceted, constant-radius fillet.
///
/// The circular cross-section is approximated by tangent planes. Each plane clips
/// the corner side of the solid, leaving one planar strip of the fillet. The first
/// milestone is deliberately limited to convex planar solids without face holes.

/// How adjacent edge fillets meet at a shared convex corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "arbitrary", derive(arbitrary::Arbitrary))]
pub enum FilletCornerStyle {
    /// Add a faceted spherical rolling-ball patch where all three edges of a trihedral
    /// corner are selected.
    #[default]
    RollingBall,
    /// Leave the planar fillet strips meeting in crisp intersections.
    Sharp,
}

/// Geometry derived for one selected edge, all from the untouched source solid.
struct FilletEdgeGeometry {
    planes: Vec<(DVec3, DVec3)>,
    adjacent_faces: [usize; 2],
}

/// Compute the tangent clipping planes for one edge without changing the source solid.
fn fillet_planes(
    polys: &Polys,
    a: DVec3,
    b: DVec3,
    radius: f64,
) -> Result<FilletEdgeGeometry, FaceEditError> {
    const SEGMENTS: usize = 8;
    if !radius.is_finite()
        || radius <= crate::tolerance::POINT_MERGE
        || radius > 10_000.0
        || !a.is_finite()
        || !b.is_finite()
        || a.length() > 10_000.0
        || b.length() > 10_000.0
    {
        return Err(FaceEditError::Degenerate);
    }
    let edge = b - a;
    if edge.length() <= crate::tolerance::POINT_MERGE {
        return Err(FaceEditError::Degenerate);
    }
    let axis = edge.normalize();
    if polys.faces.is_empty() || polys.faces.iter().any(|f| !f.holes.is_empty()) {
        return Err(FaceEditError::TooClose);
    }
    for fi in 0..polys.faces.len() {
        let plane = polys.plane(fi).ok_or(FaceEditError::Degenerate)?;
        if polys.points.iter().any(|p| plane.signed_distance(*p) > crate::tolerance::PLANARITY) {
            return Err(FaceEditError::TooClose);
        }
    }

    let tol = crate::tolerance::PLANARITY;
    let mut adjacent = Vec::new();
    for (fi, face) in polys.faces.iter().enumerate() {
        for k in 0..face.outer.len() {
            let p = polys.points[face.outer[k]];
            let q = polys.points[face.outer[(k + 1) % face.outer.len()]];
            if (p.distance(a) <= tol && q.distance(b) <= tol)
                || (p.distance(b) <= tol && q.distance(a) <= tol)
            {
                let plane = polys.plane(fi).ok_or(FaceEditError::Degenerate)?;
                let dir = if p.distance(a) <= tol { axis } else { -axis };
                let inward = plane.normal.cross(dir).normalize_or_zero();
                if inward.length_squared() < 0.99 {
                    return Err(FaceEditError::Degenerate);
                }
                adjacent.push((fi, inward));
            }
        }
    }
    if adjacent.len() != 2 || adjacent[0].0 == adjacent[1].0 {
        return Err(FaceEditError::NoSuchEdge);
    }

    // The centre of the cross-sectional circle is radius away from both face
    // planes. The two endpoint tangent planes coincide with the original faces.
    let n1 = adjacent[0].1;
    let n2 = adjacent[1].1;
    let adjacent_faces = [adjacent[0].0, adjacent[1].0];
    let dot = n1.dot(n2).clamp(-1.0, 1.0);
    if dot <= -0.999_999 {
        return Err(FaceEditError::Degenerate);
    }
    let centre_offset = (n1 + n2) * (radius / (1.0 + dot));
    // Spherical interpolation between the outward radial directions at the
    // two tangent points. Every intermediate tangent plane removes the corner.
    let u0 = -n1;
    let u1 = -n2;
    let angle = u0.dot(u1).clamp(-1.0, 1.0).acos();
    if !angle.is_finite() || angle < 1e-6 || angle > std::f64::consts::PI - 1e-6 {
        return Err(FaceEditError::Degenerate);
    }
    let mut planes = Vec::with_capacity(SEGMENTS - 1);
    for step in 1..SEGMENTS {
        let t = step as f64 / SEGMENTS as f64;
        let u = if angle.sin().abs() > 1e-8 {
            (u0 * (((1.0 - t) * angle).sin()) + u1 * ((t * angle).sin())) / angle.sin()
        } else {
            (u0 * (1.0 - t) + u1 * t).normalize()
        }.normalize_or_zero();
        if u.length_squared() < 0.99 {
            return Err(FaceEditError::Degenerate);
        }
        let point = a + centre_offset + u * radius;
        planes.push((point, u));
    }
    Ok(FilletEdgeGeometry { planes, adjacent_faces })
}

/// Replace one straight edge with a faceted constant-radius fillet.
pub fn fillet(
    polys: &mut Polys,
    a: DVec3,
    b: DVec3,
    radius: f64,
) -> Result<(), FaceEditError> {
    let geometry = fillet_planes(polys, a, b, radius)?;
    let centroid = polys.points.iter().copied().fold(DVec3::ZERO, |s, p| s + p)
        / polys.points.len() as f64;
    for (point, normal) in geometry.planes {
        clip_to_plane(polys, point, normal, centroid)?;
    }
    Ok(())
}

/// Apply all selected edge fillets from the same source solid.
/// Every edge's tangent planes are derived before clipping. In Rolling Ball mode, a
/// spherical corner patch is also added where all three edges of a trihedral vertex
/// are selected. Sharp mode leaves the strips meeting at their crisp intersections.
pub fn fillet_edges(
    polys: &mut Polys,
    edges: &[(DVec3, DVec3)],
    radius: f64,
    corner_style: FilletCornerStyle,
) -> Result<(), FaceEditError> {
    if edges.is_empty() { return Err(FaceEditError::NoSuchEdge); }
    let source = polys.clone();
    let centroid = source.points.iter().copied().fold(DVec3::ZERO, |s, p| s + p)
        / source.points.len() as f64;
    let mut all_planes = Vec::new();
    let mut edge_geometry = Vec::new();
    let mut keys = std::collections::BTreeSet::new();
    for &(a, b) in edges {
        // Use the exact endpoint bit patterns as an ordered key (f64 is not Ord).
        let mut key = [
            [a.x.to_bits(), a.y.to_bits(), a.z.to_bits()],
            [b.x.to_bits(), b.y.to_bits(), b.z.to_bits()],
        ];
        if key[1] < key[0] { key.swap(0, 1); }
        if !keys.insert(key) { return Err(FaceEditError::NoSuchEdge); }
        let geometry = fillet_planes(&source, a, b, radius)?;
        all_planes.extend(geometry.planes.iter().copied());
        edge_geometry.push((a, b, geometry.adjacent_faces));
    }
    if corner_style == FilletCornerStyle::RollingBall {
        all_planes.extend(rolling_ball_corner_planes(&source, &edge_geometry, radius)?);
    }
    let mut result = source;
    for (point, normal) in all_planes {
        clip_to_plane(&mut result, point, normal, centroid)?;
    }
    *polys = result;
    Ok(())
}

/// Add tangent planes for the spherical patch at a trihedral corner where all three
/// incident edges are selected. The three adjacent face planes uniquely locate the
/// rolling-ball centre. Boundary directions are already supplied by the edge fillets;
/// this adds only interior directions of the spherical normal triangle.
fn rolling_ball_corner_planes(
    source: &Polys,
    edges: &[(DVec3, DVec3, [usize; 2])],
    radius: f64,
) -> Result<Vec<(DVec3, DVec3)>, FaceEditError> {
    const DIVISIONS: usize = 8;
    let tol = crate::tolerance::PLANARITY;
    let mut vertices: Vec<(DVec3, Vec<usize>)> = Vec::new();
    for (edge_index, (a, b, _)) in edges.iter().enumerate() {
        for point in [*a, *b] {
            if let Some((_, incident)) = vertices.iter_mut().find(|(p, _)| p.distance(point) <= tol) {
                incident.push(edge_index);
            } else {
                vertices.push((point, vec![edge_index]));
            }
        }
    }

    let mut planes = Vec::new();
    for (vertex, incident_edges) in vertices {
        if incident_edges.len() < 3 {
            continue;
        }
        // The first rolling-ball implementation handles a three-edge, three-face
        // corner. Refuse more complicated vertices rather than silently making a
        // sharp corner while the UI says Rolling Ball.
        if incident_edges.len() != 3 {
            return Err(FaceEditError::TooClose);
        }

        let incident_faces: Vec<usize> = source.faces.iter().enumerate()
            .filter_map(|(fi, face)| {
                face.outer.iter().any(|&i| source.points[i].distance(vertex) <= tol)
                    .then_some(fi)
            })
            .collect();
        if incident_faces.len() != 3 {
            return Err(FaceEditError::TooClose);
        }

        let mut selected_pairs = std::collections::BTreeSet::new();
        for &edge_index in &incident_edges {
            let [a, b] = edges[edge_index].2;
            if !incident_faces.contains(&a) || !incident_faces.contains(&b) || a == b {
                return Err(FaceEditError::TooClose);
            }
            selected_pairs.insert(Polys::key(a, b));
        }
        let expected_pairs: std::collections::BTreeSet<(usize, usize)> = [
            Polys::key(incident_faces[0], incident_faces[1]),
            Polys::key(incident_faces[0], incident_faces[2]),
            Polys::key(incident_faces[1], incident_faces[2]),
        ].into_iter().collect();
        if selected_pairs != expected_pairs {
            return Err(FaceEditError::TooClose);
        }

        // Inward face normals define the three offset planes at distance radius.
        let inward: Vec<DVec3> = incident_faces.iter()
            .map(|&fi| source.plane(fi).map(|p| -p.normal).ok_or(FaceEditError::Degenerate))
            .collect::<Result<_, _>>()?;
        let determinant = inward[0].dot(inward[1].cross(inward[2]));
        if !determinant.is_finite() || determinant.abs() < 1e-8 {
            return Err(FaceEditError::Degenerate);
        }
        let centre_offset = (inward[1].cross(inward[2])
            + inward[2].cross(inward[0])
            + inward[0].cross(inward[1])) * (radius / determinant);
        let centre = vertex + centre_offset;

        // The spherical patch normal cone is the spherical triangle spanned by the
        // three outward face normals. Sample its interior; the edge fillet planes
        // already form the three boundary arcs.
        let outward = [-inward[0], -inward[1], -inward[2]];
        for i in 1..DIVISIONS {
            for j in 1..(DIVISIONS - i) {
                let k = DIVISIONS - i - j;
                if k == 0 { continue; }
                let normal = (outward[0] * i as f64
                    + outward[1] * j as f64
                    + outward[2] * k as f64).normalize_or_zero();
                if normal.length_squared() < 0.99 {
                    return Err(FaceEditError::Degenerate);
                }
                planes.push((centre + normal * radius, normal));
            }
        }
    }
    Ok(planes)
}

/// Clip a convex polygon solid to the side of a plane containing its old centroid.
/// The new cap is one planar facet. Reuses source vertices within POINT_MERGE so
/// sequential clips cannot introduce duplicate geometric vertices in a face loop.
fn clip_to_plane(
    polys: &mut Polys,
    point: DVec3,
    normal: DVec3,
    keep_point: DVec3,
) -> Result<(), FaceEditError> {
    let old_points = polys.points.clone();
    let old_faces = polys.faces.clone();
    let old_user_edges = polys.user_edges.clone();
    let keep_sign = if normal.dot(keep_point - point) >= 0.0 { 1.0 } else { -1.0 };
    let mut result = Polys::default();
    let mut old_to_new = vec![None; old_points.len()];
    let mut cap_points = Vec::new();

    let add_old = |idx: usize, result: &mut Polys, map: &mut Vec<Option<usize>>| -> usize {
        if let Some(n) = map[idx] { return n; }
        let n = result.points.len();
        result.points.push(old_points[idx]);
        map[idx] = Some(n);
        n
    };
    let add_point = |p: DVec3, result: &mut Polys, map: &mut Vec<Option<usize>>| -> usize {
        if let Some(old) = old_points.iter().position(|q| q.distance(p) <= crate::tolerance::POINT_MERGE) {
            return add_old(old, result, map);
        }
        if let Some(i) = result.points.iter().position(|q| q.distance(p) <= crate::tolerance::POINT_MERGE) {
            return i;
        }
        let i = result.points.len();
        result.points.push(p);
        i
    };

    for face in &old_faces {
        let mut clipped: Vec<(usize, Option<DVec3>)> = Vec::new();
        for k in 0..face.outer.len() {
            let ia = face.outer[k];
            let ib = face.outer[(k + 1) % face.outer.len()];
            let pa = old_points[ia];
            let pb = old_points[ib];
            let da = keep_sign * normal.dot(pa - point);
            let db = keep_sign * normal.dot(pb - point);
            let ina = da >= -crate::tolerance::PLANARITY;
            let inb = db >= -crate::tolerance::PLANARITY;
            if ina && inb {
                clipped.push((ib, None));
            } else if ina && !inb {
                let x = pa.lerp(pb, (da / (da - db)).clamp(0.0, 1.0));
                if x.distance(pa) <= crate::tolerance::POINT_MERGE {
                    cap_points.push(pa);
                    clipped.push((ia, None));
                } else {
                    clipped.push((usize::MAX, Some(x)));
                }
            } else if !ina && inb {
                let x = pa.lerp(pb, (da / (da - db)).clamp(0.0, 1.0));
                if x.distance(pb) <= crate::tolerance::POINT_MERGE {
                    cap_points.push(pb);
                    clipped.push((ib, None));
                } else {
                    clipped.push((usize::MAX, Some(x)));
                }
                clipped.push((ib, None));
            }
        }
        let mut ring = Vec::new();
        for (idx, p) in clipped {
            let n = if let Some(p) = p {
                cap_points.push(p);
                add_point(p, &mut result, &mut old_to_new)
            } else {
                add_old(idx, &mut result, &mut old_to_new)
            };
            if ring.last() != Some(&n) { ring.push(n); }
        }
        if ring.len() > 1 && ring.first() == ring.last() { ring.pop(); }
        ring.dedup();
        if ring.iter().copied().collect::<std::collections::BTreeSet<_>>().len() != ring.len() {
            return Err(FaceEditError::TooClose);
        }
        if ring.len() >= 3 {
            let mut kept = face.clone();
            kept.outer = ring;
            result.faces.push(kept);
        }
    }

    if cap_points.len() < 3 { return Err(FaceEditError::TooClose); }
    let centre = cap_points.iter().copied().fold(DVec3::ZERO, |s, p| s + p)
        / cap_points.len() as f64;
    let outward = -normal * keep_sign;
    let u = if outward.x.abs() < 0.8 { outward.cross(DVec3::X).normalize() }
        else { outward.cross(DVec3::Y).normalize() };
    let v = outward.cross(u);
    cap_points.sort_by(|x, y| {
        let ax = (*x - centre).dot(v).atan2((*x - centre).dot(u));
        let ay = (*y - centre).dot(v).atan2((*y - centre).dot(u));
        ax.total_cmp(&ay)
    });
    cap_points.dedup_by(|p, q| p.distance(*q) <= crate::tolerance::POINT_MERGE);
    let mut ring: Vec<usize> = cap_points.iter().map(|p| add_point(*p, &mut result, &mut old_to_new)).collect();
    if ring.iter().copied().collect::<std::collections::BTreeSet<_>>().len() != ring.len() {
        return Err(FaceEditError::TooClose);
    }
    let area = (0..ring.len()).fold(DVec3::ZERO, |s, k| {
        s + (result.points[ring[k]] - centre).cross(result.points[ring[(k + 1) % ring.len()]] - centre)
    });
    if area.dot(outward) < 0.0 { ring.reverse(); }
    result.faces.push(PolyFace::new(ring, Vec::new()));

    for (x, y) in old_user_edges {
        if let (Some(i), Some(j)) = (old_to_new[x], old_to_new[y]) {
            if result.faces.iter().any(|f| f.outer.windows(2).any(|w| w == [i, j] || w == [j, i])) {
                result.user_edges.insert(Polys::key(i, j));
            }
        }
    }
    result.compact();
    *polys = result;
    Ok(())
}
