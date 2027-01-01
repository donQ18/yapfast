//! The picture of someone's live stream, for the card over their row in a
//! voice channel: the one their client sends Discord every few minutes.

use super::*;

impl Application {
    /// Asks for the latest picture of a live stream, or lets go of the one
    /// shown.
    pub(super) fn stream_picture(&mut self, stream: Option<(String, String)>) -> Vec<Effect> {
        let Some((room, user)) = stream else {
            self.state.stream_picture = None;
            return vec![];
        };
        if self
            .state
            .stream_picture
            .as_ref()
            .is_some_and(|shown| shown.room == room && shown.user == user)
        {
            return vec![];
        }
        let asks = !self.state.preview && discord::parse_room(&room).is_some();
        self.state.stream_picture = Some(StreamPicture {
            room: room.clone(),
            user: user.clone(),
            picture: (!asks).then_some(None),
        });
        if !asks {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::StreamPicture { room, user },
        ))]
    }

    /// A stream's picture came; one whose card closed meanwhile goes.
    pub(super) fn stream_pictured(
        &mut self,
        room: String,
        user: String,
        picture: Option<Arc<Picture>>,
    ) {
        if let Some(shown) = self
            .state
            .stream_picture
            .as_mut()
            .filter(|shown| shown.room == room && shown.user == user)
        {
            shown.picture = Some(picture);
        }
    }
}
