use laravel_rust_modules::{Compiled, Modules, Statuses, module_asset, module_path};

fn modules() -> Modules {
    Modules::load(vec![
        Compiled {
            name: "Students",
            crate_name: "students",
            manifest: r#"{ "name": "Students", "alias": "stud", "priority": 2, "requires": ["Institution"], "color": "blue" }"#,
        },
        Compiled {
            name: "Institution",
            crate_name: "institution",
            manifest: r#"{ "name": "Institution", "priority": 1 }"#,
        },
        Compiled {
            name: "StudentAffairs",
            crate_name: "student_affairs",
            manifest: "not json",
        },
    ])
}

#[test]
fn modules_are_found_by_name_alias_or_crate_name_ignoring_case() {
    let modules = modules();

    assert_eq!(modules.count(), 3);
    assert!(modules.has("students"));
    assert_eq!(modules.find("STUD").map(|module| module.name()), Some("Students"));
    assert_eq!(
        modules.find("student_affairs").map(|module| module.name()),
        Some("StudentAffairs")
    );
    assert!(modules.find("Billing").is_none());
    assert!(modules.find_or_fail("Billing").is_err());
}

#[test]
fn modules_boot_in_priority_order() {
    let names: Vec<_> = modules()
        .ordered()
        .iter()
        .map(|module| module.name().to_owned())
        .collect();

    assert_eq!(names, ["StudentAffairs", "Institution", "Students"]);
}

#[test]
fn a_module_reads_its_manifest() {
    let modules = modules();
    let students = modules.find("Students").unwrap();

    assert_eq!(students.lower_name(), "students");
    assert_eq!(students.kebab_name(), "students");
    assert_eq!(students.priority(), 2);
    assert_eq!(students.get("color").and_then(|color| color.as_str()), Some("blue"));
    assert_eq!(
        students.extra_path("module.json"),
        std::path::Path::new("Modules/Students/module.json")
    );

    let requirements: Vec<_> = modules
        .requirements("Students")
        .unwrap()
        .iter()
        .map(|module| module.name().to_owned())
        .collect();
    assert_eq!(requirements, ["Institution"]);
}

#[test]
fn a_module_with_an_unreadable_manifest_keeps_its_name() {
    let modules = modules();
    let affairs = modules.find("StudentAffairs").unwrap();

    assert_eq!(affairs.name(), "StudentAffairs");
    assert_eq!(affairs.snake_name(), "student_affairs");
    assert!(affairs.is_enabled());
}

#[test]
fn modules_missing_from_the_statuses_file_are_enabled() {
    let dir = std::env::temp_dir().join(format!("laravel-modules-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("modules_statuses.json");

    let mut statuses = Statuses::read(&file);
    assert!(statuses.is_enabled("Students"));

    statuses.set("Students", false);
    statuses.write(&file).unwrap();

    let statuses = Statuses::read(&file);
    assert!(!statuses.is_enabled("Students"));
    assert!(statuses.is_enabled("Institution"));
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "{\n    \"Students\": false\n}\n"
    );

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn helpers_build_module_paths_and_asset_urls() {
    assert_eq!(
        module_path("student_affairs", ""),
        std::path::Path::new("Modules/StudentAffairs")
    );
    assert_eq!(
        module_path("Blog", "resources/views"),
        std::path::Path::new("Modules/Blog/resources/views")
    );
    assert_eq!(module_asset("Blog:img/logo.png"), "/vendor/blog/img/logo.png");
    assert_eq!(modules().asset("stud:/app.css").unwrap(), "/vendor/students/app.css");
}
