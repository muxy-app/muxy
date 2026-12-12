use muxy_protocol::{PROJECT_COLORS, ProjectDescriptor, ServerPath};

#[test]
fn new_projects_take_an_unused_color_until_every_color_is_taken() {
    let mut taken: Vec<String> = Vec::new();
    for index in 0..PROJECT_COLORS.len() * 2 {
        let directory = ServerPath(format!("/home/dev/app{index}/").into_bytes());
        let project = ProjectDescriptor::new(directory, taken.iter().map(String::as_str));
        assert_eq!(project.validate(), Ok(()));
        assert_eq!(project.name, format!("app{index}"));
        assert!(PROJECT_COLORS.contains(&project.color.as_str()));
        if index < PROJECT_COLORS.len() {
            assert!(!taken.contains(&project.color), "{index}");
        }
        taken.push(project.color);
    }
}

#[test]
fn clients_cannot_assign_the_v2_home_marker_on_creation() {
    let home = ProjectDescriptor::home(ServerPath::from("/home/dev"));
    assert_eq!(home.validate(), Ok(()));
    assert_eq!(
        muxy_protocol::ProjectMutation::Create(home).validate(),
        Err(muxy_protocol::ErrorCode::BadRequest)
    );
}
