pub(super) fn validate(bytes: &[u8]) -> Result<(), String> {
    craft_ai_agents::wingman::project_data::check_json(bytes)
}
