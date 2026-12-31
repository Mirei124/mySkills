"""Strict MCP representations of the Rust action envelope fields."""

from typing import Annotated, Literal, Union

from pydantic import BaseModel, ConfigDict, Field


class StrictModel(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)


Pixel = Annotated[int, Field(ge=-(2**63), le=2**63 - 1)]
Size = Annotated[int, Field(ge=1, le=2**32 - 1)]


class WindowTarget(StrictModel):
    id: int = Field(gt=0, le=2**64 - 1)
    pid: int | None = Field(default=None, gt=0, le=2**32 - 1)


class RequestPin(StrictModel):
    session_id: str = Field(min_length=1)
    observation_id: str | None
    request_id: str = Field(min_length=1, max_length=128)


class Region(StrictModel):
    x: int = Field(ge=0, le=2**32 - 1)
    y: int = Field(ge=0, le=2**32 - 1)
    width: Size
    height: Size


class ImageView(StrictModel):
    region: Region | None = None
    window: WindowTarget | None = None
    max_width: Size | None = None
    max_height: Size | None = None


class Screenshot(StrictModel):
    type: Literal["screenshot"]


class Guide(StrictModel):
    type: Literal["guide"]
    region: Region | None = None


class ObserveView(StrictModel):
    type: Literal["observe_view"]
    view: ImageView


class ObserveWindow(StrictModel):
    type: Literal["observe_window"]
    window: WindowTarget


class ClickElement(StrictModel):
    type: Literal["click_element"]
    element_ref: str = Field(min_length=1, max_length=128)


class Wait(StrictModel):
    type: Literal["wait"]
    duration_ms: int = Field(default=250, ge=0, le=30000)


class WaitStable(StrictModel):
    type: Literal["wait_stable"]
    frames: int = Field(ge=2, le=60)
    region: Region | None = None


class NamedControl(StrictModel):
    window: WindowTarget
    role: str = Field(min_length=1)
    name: str = Field(min_length=1)


class WindowClosed(StrictModel):
    kind: Literal["window_closed"]
    window: WindowTarget


class ControlDisappeared(StrictModel):
    kind: Literal["control_disappeared"]
    control: NamedControl


class TextVisible(StrictModel):
    kind: Literal["text_visible"]
    window: WindowTarget
    text: str = Field(min_length=1, max_length=4096)


class Selected(StrictModel):
    kind: Literal["selected"]
    control: NamedControl


class ValueChanged(StrictModel):
    kind: Literal["value_changed"]
    control: NamedControl


class RegionChanged(StrictModel):
    kind: Literal["region_changed"]
    region: Region


class WaitFor(StrictModel):
    type: Literal["wait_for"]
    condition: Annotated[
        Union[WindowClosed, ControlDisappeared, TextVisible, Selected, ValueChanged, RegionChanged],
        Field(discriminator="kind"),
    ]
    timeout_ms: int = Field(ge=1, le=30000)


class Point(StrictModel):
    x: Pixel
    y: Pixel


class PointerActions(Point):
    keys: list[str] | None = None


class Move(PointerActions):
    type: Literal["move"]


class Click(PointerActions):
    type: Literal["click"]
    button: Literal["left", "right", "wheel", "middle", "back", "forward"]


class DoubleClick(PointerActions):
    type: Literal["double_click"]


class Drag(StrictModel):
    type: Literal["drag"]
    path: list[Point] = Field(min_length=2, max_length=1000)
    keys: list[str] | None = None


class Scroll(PointerActions):
    type: Literal["scroll"]
    scroll_x: Pixel
    scroll_y: Pixel


class Keypress(StrictModel):
    type: Literal["keypress"]
    keys: list[str]


class TypeText(StrictModel):
    type: Literal["type"]
    text: str = Field(max_length=32768)
    via_clipboard: bool = False
    shift_paste: bool = False


class SequenceChord(StrictModel):
    type: Literal["keypress"]
    keys: list[str] = Field(min_length=1, max_length=3)


class SequenceWait(StrictModel):
    type: Literal["wait"]
    duration_ms: int = Field(ge=0, le=1000)


class KeySequence(StrictModel):
    type: Literal["key_sequence"]
    steps: list[Annotated[Union[SequenceChord, SequenceWait], Field(discriminator="type")]] = Field(
        min_length=1, max_length=16,
    )


Action = Annotated[
    Union[
        Screenshot, Guide, ObserveView, ObserveWindow, ClickElement, Wait, WaitFor, WaitStable,
        Move, Click, DoubleClick, Drag, Scroll, Keypress, KeySequence, TypeText,
    ],
    Field(discriminator="type"),
]
