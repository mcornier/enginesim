//! Ordres et intervalles d'allumage attendus, et coherence des manetons.
//! Tous les numeros de cylindre sont ceux du constructeur.
use enginesim_core::{mechanics, presets};

/// (id, ordre d'allumage, intervalles apres chaque allumage)
fn expected() -> Vec<(&'static str, Vec<usize>, Vec<f64>)> {
    let even = |n: usize| vec![720.0 / n as f64; n];
    vec![
        ("i1", vec![1], even(1)),
        ("i2-360", vec![1, 2], even(2)),
        ("i2-180", vec![1, 2], vec![180.0, 540.0]),
        ("i2-270", vec![1, 2], vec![270.0, 450.0]),
        ("i3", vec![1, 2, 3], even(3)),
        ("i4", vec![1, 2, 4, 3], even(4)),
        ("i4-cp", vec![1, 3, 2, 4], vec![270.0, 180.0, 90.0, 180.0]),
        ("i5", vec![1, 2, 4, 5, 3], even(5)),
        ("i6", vec![1, 5, 3, 6, 2, 4], even(6)),
        ("v2-90", vec![1, 2], vec![450.0, 270.0]),
        ("v2-75", vec![1, 2], vec![435.0, 285.0]),
        ("v4-90-360", vec![1, 2, 3, 4], vec![90.0, 270.0, 90.0, 270.0]),
        ("v4-90-180", vec![1, 3, 2, 4], vec![180.0, 270.0, 180.0, 90.0]),
        ("v6-90", vec![1, 6, 3, 5, 2, 4], [150.0, 90.0].repeat(3)),
        ("v6-60", vec![1, 4, 2, 5, 3, 6], even(6)),
        ("v8-90-cp", vec![1, 8, 7, 2, 6, 5, 4, 3], even(8)),
        ("v8-90-fp", vec![1, 5, 3, 7, 4, 8, 2, 6], even(8)),
        ("v10-90", vec![1, 6, 5, 10, 2, 7, 3, 8, 4, 9], even(10)),
        ("v12-60", vec![1, 7, 5, 11, 3, 9, 6, 12, 2, 8, 4, 10], even(12)),
        ("v12-90", vec![1, 7, 5, 11, 3, 9, 6, 12, 2, 8, 4, 10], [90.0, 30.0].repeat(6)),
        ("v12-180", vec![1, 9, 5, 12, 3, 8, 6, 10, 2, 7, 4, 11], even(12)),
        ("v16-90", vec![1, 5, 9, 13, 3, 7, 11, 15, 4, 8, 12, 16, 2, 6, 10, 14], even(16)),
        ("vr6-15", vec![1, 5, 3, 6, 2, 4], even(6)),
        ("boxer-2", vec![1, 2], even(2)),
        ("boxer-4", vec![1, 3, 2, 4], even(4)),
        ("boxer-6", vec![1, 6, 2, 4, 3, 5], even(6)),
        ("i6-n52", vec![1, 5, 3, 6, 2, 4], even(6)),
        ("i2-f800", vec![1, 2], even(2)),
        ("i2-hornet750", vec![1, 2], vec![270.0, 450.0]),
        ("i3-tplane", vec![1, 3, 2], vec![180.0, 270.0, 270.0]),
        ("i4-cbf1000", vec![1, 2, 4, 3], even(4)),
        ("i4-cb650r", vec![1, 2, 4, 3], even(4)),
        ("i4-xj600", vec![1, 2, 4, 3], even(4)),
        ("i2-cbf500", vec![1, 2], vec![180.0, 540.0]),
        ("i2-cb500f", vec![1, 2], vec![180.0, 540.0]),
    ]
}

/// Numeros constructeur dans l'ordre de la configuration (= position le long du vilebrequin) :
/// les bancs sont alternes pour que les cylindres d'un meme bras soient consecutifs.
fn maker_numbers(id: &str, n: usize) -> Vec<usize> {
    let half = match id {
        "v6-90" | "v6-60" | "boxer-6" => 3,
        "v8-90-fp" => 4,
        "v10-90" => 5,
        "v12-60" | "v12-90" | "v12-180" => 6,
        "v16-90" => 8,
        _ => return (1..=n).collect(),
    };
    (1..=half).flat_map(|q| [q, q + half]).collect()
}

#[test]
fn firing_order_and_intervals() {
    let table = expected();
    for (id, order, intervals) in table {
        let c = presets::by_id(id).unwrap();
        assert_eq!(c.cylinders.len(), order.len(), "{id}");
        let numbers = maker_numbers(id, order.len());
        let mut firing: Vec<(f64, usize)> = (0..c.cylinders.len()).map(|i| (c.firing_deg(i), numbers[i])).collect();
        firing.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(firing[0].1, 1, "{id}");
        assert!(firing[0].0.abs() < 1e-6, "{id} : le cylindre 1 allume a 0 deg");
        let got: Vec<usize> = firing.iter().map(|f| f.1).collect();
        assert_eq!(got, order, "{id} ordre");
        for (k, &want) in intervals.iter().enumerate() {
            let next = if k + 1 < firing.len() { firing[k + 1].0 } else { firing[0].0 + 720.0 };
            let d = next - firing[k].0;
            assert!(d > 1.0, "{id} : allumages simultanes");
            assert!((d - want).abs() < 1e-6, "{id} intervalle {k} : {d} au lieu de {want}");
        }
    }
}

/// Paires de cylindres et decalage du maneton du second par rapport au premier (mod 360).
#[test]
fn crankpins_are_consistent() {
    let same = |p: &[(usize, usize)], d: f64| p.iter().map(|&(a, b)| (a, b, d)).collect::<Vec<_>>();
    let cases: Vec<(&str, Vec<(usize, usize, f64)>)> = vec![
        ("i2-360", same(&[(1, 2)], 0.0)),
        ("i2-180", same(&[(1, 2)], 180.0)),
        ("i2-270", same(&[(1, 2)], 90.0)),
        ("i4", [same(&[(1, 4), (2, 3)], 0.0), same(&[(1, 2)], 180.0)].concat()),
        ("i4-cp", [same(&[(1, 4), (2, 3)], 180.0), same(&[(1, 3)], 90.0)].concat()),
        ("i6", same(&[(1, 6), (2, 5), (3, 4)], 0.0)),
        ("v2-90", same(&[(1, 2)], 0.0)),
        ("v2-75", same(&[(1, 2)], 0.0)),
        ("v4-90-360", same(&[(1, 2), (3, 4), (1, 3)], 0.0)),
        ("v4-90-180", [same(&[(1, 2), (3, 4)], 0.0), same(&[(1, 3)], 180.0)].concat()),
        ("v6-90", same(&[(1, 4), (2, 5), (3, 6)], 0.0)),
        ("v6-60", same(&[(1, 4), (2, 5), (3, 6)], 300.0)),
        ("v8-90-cp", same(&[(1, 2), (3, 4), (5, 6), (7, 8)], 0.0)),
        ("v8-90-fp", same(&[(1, 5), (2, 6), (3, 7), (4, 8)], 0.0)),
        ("v10-90", same(&[(1, 6), (2, 7), (3, 8), (4, 9), (5, 10)], 18.0)),
        ("v12-60", same(&[(1, 7), (2, 8), (3, 9), (4, 10), (5, 11), (6, 12)], 0.0)),
        ("v12-90", same(&[(1, 7), (2, 8), (3, 9), (4, 10), (5, 11), (6, 12)], 0.0)),
        ("v12-180", same(&[(1, 7), (2, 8), (3, 9), (4, 10), (5, 11), (6, 12)], 0.0)),
        ("v16-90", same(&[(1, 9), (2, 10), (3, 11), (4, 12), (5, 13), (6, 14), (7, 15), (8, 16)], 0.0)),
        ("boxer-2", same(&[(1, 2)], 180.0)),
        ("boxer-4", same(&[(1, 2), (3, 4)], 180.0)),
        ("boxer-6", same(&[(1, 4), (2, 5), (3, 6)], 180.0)),
        ("i6-n52", same(&[(1, 6), (2, 5), (3, 4)], 0.0)),
        ("i2-f800", same(&[(1, 2)], 0.0)),
        ("i2-hornet750", same(&[(1, 2)], 90.0)),
        ("i3-tplane", [same(&[(1, 3)], 180.0), same(&[(1, 2)], 270.0)].concat()),
        ("i4-cbf1000", [same(&[(1, 4), (2, 3)], 0.0), same(&[(1, 2)], 180.0)].concat()),
        ("i4-cb650r", [same(&[(1, 4), (2, 3)], 0.0), same(&[(1, 2)], 180.0)].concat()),
        ("i4-xj600", [same(&[(1, 4), (2, 3)], 0.0), same(&[(1, 2)], 180.0)].concat()),
        ("i2-cbf500", same(&[(1, 2)], 180.0)),
        ("i2-cb500f", same(&[(1, 2)], 180.0)),
    ];
    for (id, pairs) in cases {
        let c = presets::by_id(id).unwrap();
        let numbers = maker_numbers(id, c.cylinders.len());
        let pin = |num: usize| c.cylinders[numbers.iter().position(|&m| m == num).unwrap()].crank_offset_deg;
        for (a, b, want) in pairs {
            let d = (pin(b) - pin(a)).rem_euclid(360.0);
            let diff = (d - want + 180.0).rem_euclid(360.0) - 180.0;
            assert!(diff.abs() < 1e-6, "{id} manetons {a}/{b} : {d} au lieu de {want}");
        }
    }
}

/// MECA place les cylindres le long du vilebrequin dans l'ordre de la configuration.
#[test]
fn shared_throws_are_adjacent_in_config() {
    for id in ["v2-90", "v2-75", "v4-90-360", "v6-90", "v6-60", "v8-90-cp", "v8-90-fp", "v10-90",
               "v12-60", "v12-90", "v12-180", "v16-90"] {
        let c = presets::by_id(id).unwrap();
        for pair in c.cylinders.chunks(2) {
            assert_ne!(pair[0].bank, pair[1].bank, "{id}");
        }
    }
}

#[test]
fn mechanics_reports_no_error() {
    for (_, c) in presets::all() {
        for a in &mechanics::describe(&c).alerts {
            assert_ne!(a.level, "error", "{} : {}", c.id, a.message);
            assert_ne!(a.code, "simultaneous_firing", "{}", c.id);
        }
    }
}

/// Intervalles (deg) entre les allumages des cylindres qui partagent une meme sortie d'echappement.
#[test]
fn exhaust_grouping_of_requested_engines() {
    let gaps = |id: &str, cyls: [usize; 2]| {
        let c = presets::by_id(id).unwrap();
        let d = (c.firing_deg(cyls[1]) - c.firing_deg(cyls[0])).rem_euclid(720.0);
        (d.min(720.0 - d), d.max(720.0 - d))
    };
    // CBF1000 : chaque cote (1-2, 3-4) allume a 180 / 540.
    assert_eq!(gaps("i4-cbf1000", [0, 1]), (180.0, 540.0));
    assert_eq!(gaps("i4-cbf1000", [2, 3]), (180.0, 540.0));
    // XJ600 : externes (1-4) et internes (2-3) reguliers a 360.
    assert_eq!(gaps("i4-xj600", [0, 3]), (360.0, 360.0));
    assert_eq!(gaps("i4-xj600", [1, 2]), (360.0, 360.0));
}
