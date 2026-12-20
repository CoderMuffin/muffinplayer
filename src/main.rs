//#![windows_subsystem = "windows"]

use std::path::PathBuf;
use std::time::Duration;

use iced::widget::{
    Button, Text, button, column, container, mouse_area, row, rule, scrollable, slider, stack, text,
};
use iced::window::icon;
use iced::{Background, Border, Element, Font, Length, Padding, Task, alignment, color, window};
use rand::prelude::*;
use rfd::{AsyncFileDialog, FileHandle};
use rodio::Source;

#[derive(Clone, Debug)]
pub enum Message {
    Queue(Vec<PathBuf>),
    PickerDone(Option<Vec<FileHandle>>),
    Pause,
    Resume,
    Tick,
    Open,
    SkipNext,
    SkipPrevious,
    SetSeekTarget(f64),
    Seek,
    Remove(usize),
    PlayStart,
    Shuffle,
    JumpTo(usize),
    Clear,
    DismissError,
}

pub struct MuffinPlayer {
    #[allow(dead_code)]
    handle: rodio::MixerDeviceSink,
    player: rodio::Player,

    queue: Vec<PathBuf>,
    queue_position: Option<usize>,

    duration: Option<Duration>,

    seek_target: Option<f64>,

    error_toast: Option<String>,
}

impl MuffinPlayer {
    pub fn new() -> MuffinPlayer {
        let mut handle =
            rodio::DeviceSinkBuilder::open_default_sink().expect("open default audio stream");
        handle.log_on_drop(false);
        let player = rodio::Player::connect_new(&handle.mixer());

        MuffinPlayer {
            handle,
            player,
            queue: Vec::new(),
            queue_position: None,
            duration: None,
            seek_target: None,
            error_toast: None,
        }
    }

    fn next_position(&mut self) -> Option<usize> {
        match self.queue_position {
            Some(i) => (self.queue.len() > i + 1).then_some(i + 1),
            None => (self.queue.len() > 0).then_some(0),
        }
    }

    fn previous_position(&mut self) -> Option<usize> {
        match self.queue_position {
            Some(0) | None => None,
            Some(i) => Some(i - 1),
        }
    }

    fn open_source(
        path: &std::path::Path,
    ) -> Result<rodio::Decoder<std::io::BufReader<std::fs::File>>, String> {
        let file = std::fs::File::open(path).map_err(|e| format!("{e} (fs)"))?;
        rodio::Decoder::try_from(file).map_err(|e| format!("{e} (rodio)"))
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Queue(sources) => {
                for source in sources {
                    self.queue.push(source)
                }
            }
            Message::Pause => self.player.pause(),
            Message::Resume => self.player.play(),
            Message::Tick => {
                if self.player.empty() {
                    return Task::done(Message::SkipNext);
                }
            }
            Message::PlayStart => {
                self.player.clear();
                if let Some(qp) = self.queue_position
                    && let Some(path) = self.queue.get(qp)
                {
                    let source = match Self::open_source(path) {
                        Ok(source) => source,
                        Err(e) => {
                            self.error_toast = Some(e);
                            return Task::done(if self.queue.len() > 1 {
                                Message::SkipNext
                            } else {
                                Message::Pause
                            });
                        }
                    };

                    self.duration = source.total_duration();
                    self.queue_position = Some(qp);
                    self.player.append(source);
                    self.player.play();
                } else {
                    self.duration = None;
                    self.queue_position = None;
                }
            }
            Message::SkipNext => {
                self.queue_position = self.next_position();
                return Task::done(Message::PlayStart);
            }
            Message::SkipPrevious => {
                if self.player.get_pos().as_secs() < 5 {
                    self.queue_position = self.previous_position();
                }
                return Task::done(Message::PlayStart);
            }
            Message::SetSeekTarget(time) => self.seek_target = Some(time),
            Message::Seek => {
                if let Some(time) = self.seek_target.take() {
                    self.player
                        .try_seek(Duration::from_secs(time as u64))
                        .unwrap_or_else(|error| self.error_toast = Some(error.to_string()));
                }
            }
            Message::Open => {
                return Task::perform(AsyncFileDialog::new().pick_files(), Message::PickerDone);
            }
            Message::PickerDone(None) => {}
            Message::PickerDone(Some(handles)) => {
                return Task::done(Message::Queue(
                    handles
                        .iter()
                        .map(|handle| handle.path().to_owned())
                        .collect(),
                ));
            }
            Message::Remove(i) => {
                self.queue.remove(i);
                if let Some(qp) = self.queue_position {
                    if i < qp {
                        self.queue_position = self.previous_position();
                    } else if qp == i {
                        return Task::done(Message::PlayStart);
                    }
                }
            }
            Message::Shuffle => {
                let mut shuffled_indexed = std::mem::take(&mut self.queue)
                    .into_iter()
                    .enumerate()
                    .collect::<Vec<_>>();
                shuffled_indexed.shuffle(&mut rand::rng());

                if let Some(qp) = self.queue_position {
                    self.queue_position = shuffled_indexed.iter().position(|(i, _)| *i == qp);
                }

                self.queue = shuffled_indexed.into_iter().map(|(_, item)| item).collect();
            }
            Message::JumpTo(i) => {
                self.queue_position = Some(i);
                return Task::done(Message::PlayStart);
            }
            Message::Clear => {
                self.queue_position = None;
                self.queue.clear();
                return Task::done(Message::PlayStart);
            }
            Message::DismissError => self.error_toast = None,
        }

        Task::none()
    }

    pub fn view(&self) -> Element<'_, Message> {
        let position_secs = self.player.get_pos().as_secs();
        let duration_secs = self.duration.map(|d| d.as_secs());

        stack![
            column![
                scrollable(
                    column(self.queue.iter().enumerate().map(|(i, item)| {
                        row![
                            mouse_area(
                                text!("{}", item.to_string_lossy())
                                    .width(Length::Fill)
                                    .style(move |theme: &iced::Theme| text::Style {
                                        color: Some(
                                            if self.queue_position.is_some_and(|qp| qp == i) {
                                                theme.palette().primary
                                            } else {
                                                theme.palette().text
                                            }
                                        )
                                    })
                            )
                            .on_press(Message::JumpTo(i)),
                            icon_button("delete").on_press(Message::Remove(i))
                        ]
                        .into()
                    }))
                    .padding(Padding::new(10.0).right(8))
                )
                .height(Length::Fill)
                .width(Length::Fill),
                rule::horizontal(1),
                column![
                    row![
                        icon_button("queue_music").on_press(Message::Open),
                        icon_button("shuffle").on_press(Message::Shuffle),
                        icon_button("delete_forever").on_press(Message::Clear),
                    ]
                    .spacing(10),
                    text!(
                        "{}",
                        self.queue_position
                            .map_or("Nothing playing".into(), |qp| self.queue[qp]
                                .to_string_lossy())
                    ),
                    row![
                        icon_button("skip_previous").on_press(Message::SkipPrevious),
                        icon_button(if self.player.is_paused() {
                            "play_circle"
                        } else {
                            "pause_circle"
                        })
                        .on_press(if self.player.is_paused() {
                            Message::Resume
                        } else {
                            Message::Pause
                        }),
                        icon_button("skip_next").on_press(Message::SkipNext),
                        match duration_secs {
                            Some(_) => text!("{}:{:02}", position_secs / 60, position_secs % 60),
                            None => text("--:--"),
                        },
                        slider(
                            0.0..=duration_secs.unwrap_or(0) as f64,
                            self.seek_target.unwrap_or(position_secs as f64),
                            |value| { Message::SetSeekTarget(value) }
                        )
                        .on_release(Message::Seek),
                        match duration_secs {
                            Some(duration_secs) =>
                                text!("{}:{:02}", duration_secs / 60, duration_secs % 60),
                            None => text("--:--"),
                        }
                    ]
                    .align_y(alignment::Vertical::Center)
                    .spacing(10)
                ]
                .align_x(alignment::Horizontal::Center)
                .padding(10)
            ]
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(alignment::Horizontal::Center),
            self.error_toast.as_ref().map(|message| container(
                button(text!("Error: {}", message))
                    .on_press(Message::DismissError)
                    .style(|_, _| {
                        button::Style {
                            background: Some(Background::Color(color!(0x993344, 0.8))),
                            text_color: color!(0xffffff),
                            border: Border::default().rounded(8),
                            ..Default::default()
                        }
                    })
            )
            .align_right(Length::Fill)
            .align_top(Length::Fill)
            .padding(10))
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    pub fn title(&self) -> String {
        "MuffinPlayer".to_string()
    }

    pub fn subscription(&self) -> iced::Subscription<Message> {
        iced::time::every(Duration::from_millis(100)).map(|_| Message::Tick)
    }
}

fn icon(name: &'static str) -> Text<'static> {
    text(name)
        .size(24)
        .font(Font::with_name("Material Icons"))
        .align_y(alignment::Vertical::Center)
        .align_x(alignment::Horizontal::Center)
        .shaping(text::Shaping::Advanced)
}

fn icon_button(name: &'static str) -> Button<'static, Message> {
    button(icon(name))
        .width(32)
        .height(32)
        .style(|theme, status| button::Style {
            background: match status {
                button::Status::Active => None,
                button::Status::Pressed => Some(Background::Color(color!(0xffffff, 0.1))),
                button::Status::Disabled | button::Status::Hovered => {
                    Some(Background::Color(color!(0xffffff, 0.2)))
                }
            },
            text_color: theme.palette().text,
            border: Border::default().rounded(100),
            ..Default::default()
        })
        .padding(0)
}

fn main() -> iced::Result {
    iced::application(MuffinPlayer::new, MuffinPlayer::update, MuffinPlayer::view)
        .title(MuffinPlayer::title)
        .font(include_bytes!("../resources/MaterialIcons-Regular.ttf"))
        .subscription(MuffinPlayer::subscription)
        .window(window::Settings {
            icon: icon::from_file_data(include_bytes!("../resources/muffin3d.png"), None).ok(),
            ..Default::default()
        })
        .centered()
        .run()
}
