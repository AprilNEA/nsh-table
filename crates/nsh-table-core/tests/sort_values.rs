//! A custom sort extractor can return different variants for different rows.
//! Comparison must still be transitive, including across numeric type boundaries.

use std::cmp::Ordering::{Equal, Greater, Less};

use nsh_table_core::SortValue::{self, Bool, Float, Int, Natural, Text};

#[test]
fn integer_comparison_does_not_round_through_f64() {
    let exact = 1_i64 << 53;
    for (n, x, expected) in [
        (exact, exact as f64, Equal),
        (exact + 1, exact as f64, Greater),
        (-exact - 1, -(exact as f64), Less),
        (i64::MAX, i64::MAX as f64, Less),
        (i64::MIN, i64::MIN as f64, Equal),
        (i64::MIN, (i64::MIN as f64).next_down(), Greater),
        (i64::MIN + 1, i64::MIN as f64, Greater),
        (i64::MAX, (i64::MAX as f64).next_down(), Greater),
        (5, 5.25, Less),
        (-5, -5.25, Greater),
        (0, -f64::MIN_POSITIVE, Greater),
        (0, f64::MIN_POSITIVE, Less),
        (0, -0.0, Greater),
        (0, 0.0, Equal),
        (0, f64::NAN, Less),
        (i64::MAX, f64::INFINITY, Less),
        (i64::MIN, f64::NEG_INFINITY, Greater),
    ] {
        assert_eq!(Int(n).cmp_asc(&Float(x)), expected, "{n} vs {x:?}");
        assert_eq!(Float(x).cmp_asc(&Int(n)), expected.reverse());
    }
}

#[test]
fn equal_prefixes_do_not_split_numeric_runs_or_require_utf8_boundaries() {
    for n in [0, 1, 30, 31, 32, 33, 63, 64, 65, 8_191] {
        let prefix = "x".repeat(n);
        for (left, right, natural, lexical) in [
            ("19", "100", Less, Greater),
            ("2", "02", Less, Greater),
            ("1230001", "1239", Greater, Less),
            ("000", "0000", Less, Less),
            ("汉HOST-2", "汉host-10", Less, Greater),
            ("Éast", "ÉAST", Greater, Greater),
            ("東京", "東京", Equal, Equal),
        ] {
            let a = format!("{prefix}{left}");
            let b = format!("{prefix}{right}");
            assert_eq!(nsh_table_core::natural_cmp(&a, &b), natural);
            assert_eq!(Text(a).cmp_asc(&Text(b)), lexical);
        }
    }
}

#[test]
fn mixed_variants_form_a_consistent_order_without_text_coercion() {
    let keys = [
        Float(f64::NEG_INFINITY),
        Int(i64::MIN),
        Int(-2),
        Int(-1),
        Float(-0.5),
        Float(-0.0),
        Int(0),
        Float(0.0),
        Float(0.1),
        Int(2),
        Float(2.0),
        Float((1_i64 << 53) as f64),
        Int((1_i64 << 53) + 1),
        Int(i64::MAX),
        Float(i64::MAX as f64),
        Float(f64::INFINITY),
        Bool(false),
        Bool(true),
        Natural("-1".into()),
        Natural("host-2".into()),
        Natural("host-02".into()),
        Natural("host-10".into()),
        Text("host-10".into()),
        Text("host-2".into()),
        Float(f64::NAN),
        Float(-f64::NAN),
        SortValue::None,
    ];
    for (i, a) in keys.iter().enumerate() {
        assert_eq!(a.cmp_asc(a), Equal);
        for (j, b) in keys.iter().enumerate() {
            assert_eq!(a.cmp_asc(b), b.cmp_asc(a).reverse());
            if i < j {
                assert_ne!(a.cmp_asc(b), Greater, "{a:?} vs {b:?}");
            }
            for c in &keys {
                if a.cmp_asc(b) != Greater && b.cmp_asc(c) != Greater {
                    assert_ne!(a.cmp_asc(c), Greater, "{a:?} <= {b:?} <= {c:?}");
                }
                if a.cmp_asc(b) == Equal {
                    assert_eq!(a.cmp_asc(c), b.cmp_asc(c), "{a:?} == {b:?} vs {c:?}");
                }
            }
        }
    }
}
