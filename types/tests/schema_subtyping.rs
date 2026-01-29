//! Property-based tests for SchemaType subtyping (PartialOrd).
//!
//! Subtyping properties:
//! - Reflexivity: ∀s. s ≤ s
//! - Transitivity: ∀a,b,c. (a ≤ b ∧ b ≤ c) → a ≤ c
//! - Antisymmetry: ∀a,b. (a ≤ b ∧ b ≤ a) → a = b
//! - Top element: Object({}) is supertype of all objects
//! - Integer ≤ Number coercion

use proptest::prelude::*;
use std::collections::HashMap;
use test_strategy::proptest;
use types::schema::SchemaType;

/// Generate a SchemaType with bounded depth to avoid infinite recursion.
fn arb_schema_type(depth: usize) -> impl Strategy<Value = SchemaType> {
    if depth == 0 {
        // Base cases only
        prop_oneof![
            Just(SchemaType::Null),
            Just(SchemaType::Boolean),
            Just(SchemaType::Integer { minimum: None, maximum: None }),
            Just(SchemaType::Number { minimum: None, maximum: None }),
            Just(SchemaType::String { min_length: None, max_length: None, pattern: None }),
        ]
        .boxed()
    } else {
        // Include recursive cases
        prop_oneof![
            // Base cases
            Just(SchemaType::Null),
            Just(SchemaType::Boolean),
            // Integer with optional constraints
            (prop::option::of(-1000i64..1000i64), prop::option::of(-1000i64..1000i64))
                .prop_map(|(min, max)| SchemaType::Integer { 
                    minimum: min, 
                    maximum: max.map(|m| if min.is_some() && m < min.unwrap() { min.unwrap() } else { m })
                }),
            // Number with optional constraints
            (prop::option::of(-1000.0f64..1000.0f64), prop::option::of(-1000.0f64..1000.0f64))
                .prop_map(|(min, max)| SchemaType::Number { 
                    minimum: min, 
                    maximum: max.map(|m| if min.is_some() && m < min.unwrap() { min.unwrap() } else { m })
                }),
            // String with optional constraints
            Just(SchemaType::String { min_length: None, max_length: None, pattern: None }),
            // Enum with 1-3 values
            prop::collection::vec("[a-z]{1,5}", 1..4)
                .prop_map(|values| SchemaType::Enum(values)),
            // Array (recursive)
            arb_schema_type(depth - 1).prop_map(|item| SchemaType::Array {
                items: Box::new(item),
                min_items: None,
                max_items: None,
            }),
            // Object with 0-2 properties (recursive)
            prop::collection::hash_map("[a-z]{1,3}", arb_schema_type(depth - 1), 0..3)
                .prop_map(|props| SchemaType::Object { properties: props, required: Vec::new() }),
        ]
        .boxed()
    }
}

/// Strategy for generating SchemaType with depth 2.
fn arb_schema() -> impl Strategy<Value = SchemaType> {
    arb_schema_type(2)
}

/// Strategy for generating object schemas specifically (for TOP element tests).
fn arb_object_schema() -> impl Strategy<Value = SchemaType> {
    prop::collection::hash_map("[a-z]{1,3}", arb_schema_type(1), 0..4)
        .prop_map(|props| SchemaType::Object { properties: props, required: Vec::new() })
}

mod subtyping_laws {
    use super::*;

    /// Reflexivity: Every schema is a subtype of itself.
    #[proptest]
    fn reflexivity(#[strategy(arb_schema())] s: SchemaType) {
        assert!(s <= s, "Reflexivity violated: {:?} should be <= itself", s);
    }

    /// Transitivity: If a ≤ b and b ≤ c, then a ≤ c.
    #[proptest]
    fn transitivity(
        #[strategy(arb_schema())] a: SchemaType,
        #[strategy(arb_schema())] b: SchemaType,
        #[strategy(arb_schema())] c: SchemaType,
    ) {
        if a <= b && b <= c {
            assert!(a <= c, "Transitivity violated: {:?} ≤ {:?} ≤ {:?} but {:?} ≰ {:?}", a, b, c, a, c);
        }
    }

    /// Antisymmetry: If a ≤ b and b ≤ a, then a = b.
    #[proptest]
    fn antisymmetry(
        #[strategy(arb_schema())] a: SchemaType,
        #[strategy(arb_schema())] b: SchemaType,
    ) {
        if a <= b && b <= a {
            assert_eq!(a, b, "Antisymmetry violated: {:?} ≤ {:?} and {:?} ≤ {:?} but not equal", a, b, b, a);
        }
    }
}

mod type_coercion {
    use super::*;

    /// Integer is always a subtype of Number (with same or no constraints).
    #[proptest]
    fn integer_subtype_of_number(
        #[strategy(prop::option::of(-1000i64..1000i64))] min: Option<i64>,
        #[strategy(prop::option::of(-1000i64..1000i64))] max: Option<i64>,
    ) {
        let int_schema = SchemaType::Integer { minimum: min, maximum: max };
        let num_schema = SchemaType::Number { 
            minimum: min.map(|v| v as f64), 
            maximum: max.map(|v| v as f64),
        };
        
        assert!(
            int_schema <= num_schema,
            "Integer {:?} should be subtype of Number {:?}",
            int_schema, num_schema
        );
    }

    /// Number is NOT a subtype of Integer (unless both are the same).
    #[test]
    fn number_not_subtype_of_integer() {
        let num = SchemaType::Number { minimum: None, maximum: None };
        let int = SchemaType::Integer { minimum: None, maximum: None };
        
        assert!(!(num <= int), "Number should not be subtype of Integer");
    }
}

mod top_element {
    use super::*;

    /// Empty object is TOP: all objects are subtypes of Object({}).
    #[proptest]
    fn empty_object_is_top(#[strategy(arb_object_schema())] obj: SchemaType) {
        let top = SchemaType::Object { properties: HashMap::new(), required: Vec::new() };
        
        assert!(
            obj <= top,
            "Object {:?} should be subtype of empty object (TOP)",
            obj
        );
    }

    /// TOP is unique: if x is supertype of all objects, then x = Object({}).
    #[test]
    fn top_is_unique() {
        let top = SchemaType::Object { properties: HashMap::new(), required: Vec::new() };
        
        // TOP is a subtype of itself (reflexivity)
        assert!(top <= top);
        
        // Any object with properties is NOT a supertype of TOP
        let mut props = HashMap::new();
        props.insert("a".to_string(), SchemaType::Null);
        let with_props = SchemaType::Object { properties: props, required: Vec::new() };
        
        assert!(!(top <= with_props), "TOP should not be subtype of object with required properties");
    }
}

mod array_covariance {
    use super::*;

    /// Array covariance: if a ≤ b, then Array<a> ≤ Array<b>.
    #[proptest]
    fn array_covariant(
        #[strategy(arb_schema_type(1))] a: SchemaType,
        #[strategy(arb_schema_type(1))] b: SchemaType,
    ) {
        if a <= b {
            let arr_a = SchemaType::Array { 
                items: Box::new(a.clone()), 
                min_items: None, 
                max_items: None,
            };
            let arr_b = SchemaType::Array { 
                items: Box::new(b.clone()), 
                min_items: None, 
                max_items: None,
            };
            
            assert!(
                arr_a <= arr_b,
                "Array covariance violated: {:?} ≤ {:?} but Array<{:?}> ≰ Array<{:?}>",
                a, b, a, b
            );
        }
    }

    /// Array with items constraints: more restrictive (larger min, smaller max) is subtype.
    #[test]
    fn array_item_constraints_subtyping() {
        let narrow = SchemaType::Array {
            items: Box::new(SchemaType::Null),
            min_items: Some(2),
            max_items: Some(5),
        };
        let wide = SchemaType::Array {
            items: Box::new(SchemaType::Null),
            min_items: Some(1),
            max_items: Some(10),
        };
        
        assert!(narrow <= wide, "Narrower array constraints should be subtype of wider");
    }
}

mod object_covariance {
    use super::*;

    /// Object depth covariance: if a ≤ b, then {k: a} ≤ {k: b}.
    #[proptest]
    fn object_depth_covariant(
        #[strategy("[a-z]{1,3}")] key: String,
        #[strategy(arb_schema_type(1))] a: SchemaType,
        #[strategy(arb_schema_type(1))] b: SchemaType,
    ) {
        if a <= b {
            let mut props_a = HashMap::new();
            props_a.insert(key.clone(), a.clone());
            let obj_a = SchemaType::Object { properties: props_a, required: Vec::new() };
            
            let mut props_b = HashMap::new();
            props_b.insert(key.clone(), b.clone());
            let obj_b = SchemaType::Object { properties: props_b, required: Vec::new() };
            
            assert!(
                obj_a <= obj_b,
                "Object depth covariance violated: {:?} ≤ {:?} but {{{}:{:?}}} ≰ {{{}:{:?}}}",
                a, b, key, a, key, b
            );
        }
    }

    /// Object width subtyping: more properties = more specific = subtype.
    #[test]
    fn object_width_subtyping() {
        let mut narrow = HashMap::new();
        narrow.insert("a".to_string(), SchemaType::Null);
        
        let mut wide = HashMap::new();
        wide.insert("a".to_string(), SchemaType::Null);
        wide.insert("b".to_string(), SchemaType::Boolean);
        
        let obj_narrow = SchemaType::Object { properties: narrow, required: Vec::new() };
        let obj_wide = SchemaType::Object { properties: wide, required: Vec::new() };
        
        // More properties = more specific = subtype
        assert!(obj_wide <= obj_narrow, "Object with more properties should be subtype");
        assert!(!(obj_narrow <= obj_wide), "Object with fewer properties should not be subtype of one with more");
    }
}

/// Test specific known subtyping relationships.
mod known_relationships {
    use super::*;

    #[test]
    fn null_not_subtype_of_boolean() {
        assert!(!(SchemaType::Null <= SchemaType::Boolean));
    }

    #[test]
    fn boolean_not_subtype_of_null() {
        assert!(!(SchemaType::Boolean <= SchemaType::Null));
    }

    #[test]
    fn string_not_subtype_of_integer() {
        let s = SchemaType::String { min_length: None, max_length: None, pattern: None };
        let i = SchemaType::Integer { minimum: None, maximum: None };
        assert!(!(s <= i));
    }

    #[test]
    fn integer_range_subtyping_requires_implementation() {
        // NOTE: Range subtyping for integers is not currently implemented.
        // [0, 10] SHOULD be a subtype of [-100, 100], but the current
        // PartialOrd only checks equality for constraints.
        let narrow = SchemaType::Integer { minimum: Some(0), maximum: Some(10) };
        let wide = SchemaType::Integer { minimum: Some(-100), maximum: Some(100) };
        
        // For now, these are incomparable (not equal, not subtypes)
        assert!(!(narrow <= wide) && !(wide <= narrow), 
            "Currently no range subtyping for integers");
    }

    #[test]
    fn integer_unconstrained_subtyping_requires_implementation() {
        // NOTE: Constraint subtyping is not currently implemented.
        // Constrained SHOULD be subtype of unconstrained.
        let constrained = SchemaType::Integer { minimum: Some(0), maximum: Some(100) };
        let unconstrained = SchemaType::Integer { minimum: None, maximum: None };
        
        // For now, these are incomparable (not equal, not subtypes)
        assert!(!(constrained <= unconstrained) && !(unconstrained <= constrained),
            "Currently no constraint subtyping for integers");
    }
}
