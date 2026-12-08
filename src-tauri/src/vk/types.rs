use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VkUserProfile {
    pub id: i64,
    pub first_name: String,
    pub last_name: String,
    pub screen_name: Option<String>,
    pub photo_100: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VkGroupProfile {
    pub id: i64,
    pub name: String,
    pub screen_name: Option<String>,
    pub photo_100: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VkConversationSummary {
    pub peer_id: i64,
    pub peer_type: String,
    pub title: String,
    pub photo_url: Option<String>,
    pub last_message_id: Option<i64>,
    pub last_message_date: Option<i64>,
    pub last_message_preview: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationsPage {
    pub count: i64,
    pub items: Vec<VkConversationSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VkRemoteAlbumDto {
    pub owner_id: i64,
    pub album_id: i64,
    pub owner_name: String,
    pub title: String,
    pub description: String,
    pub size: i64,
    pub cover_url: Option<String>,
    pub is_system: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VkAlbumsListResponse {
    pub owner_id: i64,
    pub owner_name: String,
    pub items: Vec<VkRemoteAlbumDto>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn deserializes_snake_case_vk_api_profiles() {
        let user_json = json!({
            "id": 12345,
            "first_name": "Иван",
            "last_name": "Петров",
            "screen_name": "ivan_p",
            "photo_100": "https://sun9-1.userapi.com/u100.jpg"
        });
        let u: VkUserProfile = serde_json::from_value(user_json).unwrap();
        assert_eq!(u.first_name, "Иван");
        assert_eq!(u.last_name, "Петров");

        let group_json = json!({
            "id": 999,
            "name": "Test Group",
            "screen_name": "testgroup",
            "photo_100": "https://sun9-1.userapi.com/g100.jpg"
        });
        let g: VkGroupProfile = serde_json::from_value(group_json).unwrap();
        assert_eq!(g.name, "Test Group");
    }
}
