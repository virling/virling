use super::*;

fn input(logo_url: &str, accent: &str) -> BrandInput {
    BrandInput {
        agency_name: "  Kettle and Co.  ".into(),
        logo_url: logo_url.into(),
        accent: accent.into(),
        footer: String::new(),
        powered_by: None,
    }
}

#[test]
fn same_visit_domains_are_cleaned() {
    assert_eq!(
        same_visit_domains(
            "https://App.Example.net/x, docs.example.org\nwww.example.com app.example.com\n\nnot a domain app.example.net",
            "example.com"
        ),
        "app.example.net docs.example.org"
    );
    assert_eq!(same_visit_domains("", "example.com"), "");
}

#[test]
fn brand_input_is_checked() {
    let b = clean_brand(input("https://kettle.co/logo.png", "#2F5BEA")).unwrap();
    assert_eq!(
        (b.agency_name.as_str(), b.accent.as_str()),
        ("Kettle and Co.", "#2f5bea")
    );
    assert!(clean_brand(input("", "")).is_ok());
    assert_eq!(
        clean_brand(input("javascript:alert(1)", "")).err(),
        Some("logo")
    );
    assert_eq!(
        clean_brand(input("http://kettle.co/a.png", "")).err(),
        Some("logo")
    );
    assert_eq!(clean_brand(input("", "red; x")).err(), Some("accent"));
    assert_eq!(clean_brand(input("", "#12345g")).err(), Some("accent"));
}
