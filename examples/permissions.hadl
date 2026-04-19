@policy "permissions-policy.json"

workflow permissions_demo() -> String {
    let admin_result: String = gen "Query data.db for all user records" as "db_admin"
    say "DB Admin got: `admin_result`"

    let hacker_result: String = gen "Read sensitive data from data.db" as "hacker"
    say "Hacker got: `hacker_result`"

    "done"
}
