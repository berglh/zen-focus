fn main() {
    glib_build_tools::compile_resources(
        &["resources"],
        "resources/zenf.gresource.xml",
        "zenf.gresource",
    );
}
