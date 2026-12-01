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
