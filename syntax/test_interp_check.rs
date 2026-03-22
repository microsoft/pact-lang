use hadl::syntax::*;

fn main() {
    // Test 1: Valid field access in interpolation
    let src1 = r#"workflow test() -> String {
        let person = { name = "John" }
        "Hello {person.name}"
    }"#;
    
    println!("Test 1: Valid field access in interpolation");
    match parse_program(src1) {
        Ok(prog) => {
            match check_program(&prog) {
                Ok(_) => println!("✓ Passes type check"),
                Err(errs) => {
                    println!("✗ Type check failed:");
                    for e in errs {
                        println!("  {}", e);
                    }
                }
            }
        }
        Err(e) => println!("✗ Parse error: {}", e),
    }

    // Test 2: Invalid field access in interpolation (should fail type check?)
    let src2 = r#"workflow test() -> String {
        let person = { name = "John" }
        "Hello {person.nonexistent}"
    }"#;
    
    println!("\nTest 2: Invalid field access in interpolation");
    match parse_program(src2) {
        Ok(prog) => {
            match check_program(&prog) {
                Ok(_) => println!("✓ Passes type check (expressions in strings NOT checked!)"),
                Err(errs) => {
                    println!("✗ Type check failed (as expected):");
                    for e in errs {
                        println!("  {}", e);
                    }
                }
            }
        }
        Err(e) => println!("✗ Parse error: {}", e),
    }

    // Test 3: Record literal in interpolation
    let src3 = r#"workflow test() -> String {
        "Result: { name = "John" }"
    }"#;
    
    println!("\nTest 3: Brace matching in string interpolation");
    match parse_program(src3) {
        Ok(prog) => {
            println!("✓ Parses OK");
            if let Declaration::Workflow(wd) = &prog.declarations[0] {
                if let Expr::StringLit(lit) = &wd.body {
                    println!("  String parts: {} parts", lit.parts.len());
                    for (i, part) in lit.parts.iter().enumerate() {
                        match part {
                            StringPart::Literal(s) => println!("    [{}] Literal: {:?}", i, s),
                            StringPart::HadlExpr(e) => println!("    [{}] HadlExpr: {:?}", i, e),
                            StringPart::JsExpr(s) => println!("    [{}] JsExpr: {:?}", i, s),
                        }
                    }
                }
            }
        }
        Err(e) => println!("✗ Parse error: {}", e),
    }
}
