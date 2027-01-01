import { window } from '@kit.ArkUI';
import { Glass, Keys, Spot } from './Glass';
import { FONT, Pill, Round } from './Look';
import { say } from './Say';
import { Sight } from './Sight';
import { wunoo, Wunoo } from './Wunoo';

/** HarmonyOS says when there is something to draw on. */
class Place extends XComponentController {
  sight: Sight | null = null;

  onSurfaceCreated(surface: string): void {
    this.sight?.on(surface);
  }

  onSurfaceDestroyed(): void {
    this.sight?.on();
  }
}

/** What a text field holds so that there is always something to take away. */
const FILLER: string = '    ';

/** The screen of another device, and nothing but that. */
@ComponentV2
export struct SightView {
  @Param @Require sight: Sight;
  @Local w: Wunoo = wunoo;
  @Local glass: Glass = new Glass();
  @Local bar: boolean = true;
  @Local typing: boolean = false;
  /** Held for the next key, as fingers on glass can hold nothing. */
  @Local with: number = 0;
  private place: Place = new Place();
  private hides: number = 0;

  @Computed
  get phone(): boolean {
    const kind = this.w.peers.find(p => p.id === this.sight.peer)?.kind;
    return kind === 'phone' || kind === 'tablet';
  }

  @Computed
  get name(): string {
    return this.w.nameOf(this.sight.peer);
  }

  aboutToAppear(): void {
    this.place.sight = this.sight;
    this.glass.act = what => this.sight.act(what);
    this.glass.touched = () => {
      this.bar = false;
    };
    this.glass.tapped = () => {
      this.bar = !this.bar;
      this.soon();
    };
    this.changed();
    this.awake(true);
  }

  aboutToDisappear(): void {
    this.glass.stay();
    clearTimeout(this.hides);
    this.awake(false);
  }

  private awake(on: boolean): void {
    window.getLastWindow(this.getUIContext().getHostContext()).then(w => w.setWindowKeepScreenOn(on)).catch(() => {
      // Then it goes dark after a while.
    });
  }

  @Monitor('sight.width', 'sight.height', 'sight.used')
  changed(): void {
    this.glass.phone = this.phone;
    this.glass.used = this.sight.used;
    this.glass.size(this.glass.width, this.glass.height, this.sight.width, this.sight.height);
    if (!this.sight.used) {
      this.typing = false;
    }
    this.soon();
  }

  /** What lies over the picture goes away by itself. */
  private soon(): void {
    clearTimeout(this.hides);
    this.hides = setTimeout(() => {
      if (this.sight.width > 0) {
        this.bar = false;
      }
    }, 5000);
  }

  private press(key: number): void {
    this.sight.act({ a: 'press', key: key, with: this.with });
    this.with = 0;
  }

  private write(text: string): void {
    if (this.with === 0) {
      this.sight.act({ a: 'write', text: text });
      return;
    }
    for (const c of text) {
      this.press(Keys.of(c.codePointAt(0) ?? 0));
    }
  }

  private fingers(e: TouchEvent): void {
    // A mouse says more elsewhere.
    if (e.source === SourceType.Mouse) {
      return;
    }
    const time = e.timestamp / 1000000;
    const spot = (t: TouchObject): Spot => {
      return { x: t.x, y: t.y };
    };
    // Whoever goes up is still among them.
    const one = e.changedTouches[0];
    const others = e.touches.filter(t => t.id !== one.id).map(spot);
    if (e.type === TouchType.Down) {
      this.glass.down(others.concat([spot(one)]), time);
    } else if (e.type === TouchType.Move) {
      this.glass.move(e.touches.map(spot), time);
    } else {
      this.glass.up(spot(one), others, time, e.type === TouchType.Up);
    }
  }

  private mouse(e: MouseEvent): void {
    if (!this.sight.used) {
      return;
    }
    const at: Spot = { x: e.x, y: e.y };
    if (e.action === MouseAction.Press || e.action === MouseAction.Release) {
      const button = e.button === MouseButton.Right ? 'right' : e.button === MouseButton.Middle ? 'middle' : 'left';
      this.glass.touch(at, e.action === MouseAction.Press, button);
    } else if (e.action === MouseAction.Move) {
      this.glass.go(at);
    }
  }

  @Builder
  words(title: string, text: string, does: string) {
    Column({ space: 8 }) {
      Text(title).fontFamily(FONT).fontSize(22).fontWeight(FontWeight.Medium).fontColor(Color.White).textAlign(TextAlign.Center)
      if (text !== '') {
        Text(text).fontFamily(FONT).fontSize(16).fontColor('#C3C8E2').textAlign(TextAlign.Center)
      }
      Pill({ text: does, fill: '#272C54', ink: Color.White, does: () => this.sight.close() })
    }
    .justifyContent(FlexAlign.Center)
    .width('100%')
    .height('100%')
    .padding(32)
    .backgroundColor(this.sight.width === 0 ? '#101326' : '#B8101326')
  }

  @Builder
  controls() {
    Column() {
      Row({ space: 4 }) {
        Text(this.name).fontFamily(FONT).fontSize(16).fontWeight(FontWeight.Medium).fontColor($r('app.color.on_there'))
          .maxLines(1).textOverflow({ overflow: TextOverflow.Ellipsis }).layoutWeight(1).padding({ left: 16 })
        if (this.sight.canHear) {
          Round({ icon: this.sight.heard ? $r('app.media.volume') : $r('app.media.muted'), label: this.sight.heard ? say("Mute") : say("Hear it here"),
            ink: $r('app.color.on_there'), does: () => this.sight.hear(!this.sight.heard) })
        }
        if (this.sight.used) {
          Round({ icon: $r('app.media.keys'), label: say("Type"), ink: $r('app.color.on_there'), does: () => {
            this.typing = true;
          } })
        }
        Round({ icon: $r('app.media.close'), label: say("Stop looking"), ink: $r('app.color.on_there'), does: () => this.sight.close() })
      }
      .width('100%')

      if (this.sight.used && this.phone) {
        Row() {
          Round({ icon: $r('app.media.back'), label: say("Back"), ink: $r('app.color.on_there'), does: () => this.press(Keys.back) })
          Round({ icon: $r('app.media.home'), label: say("Home"), ink: $r('app.color.on_there'), does: () => this.press(Keys.home) })
          Round({ icon: $r('app.media.apps'), label: say("Open apps"), ink: $r('app.color.on_there'), does: () => this.press(Keys.apps) })
        }
        .justifyContent(FlexAlign.SpaceAround)
        .width('100%')
      }
      if (this.sight.mayAsk) {
        Pill({ text: say("Use it from here"), fill: '#242A1C00', ink: $r('app.color.on_there'), wide: true, does: () => this.sight.askHands() })
      }
    }
    .padding(4)
    .margin(12)
    .constraintSize({ maxWidth: 460 })
    .borderRadius(28)
    .backgroundColor($r('app.color.there'))
  }

  @Builder
  oneKey(name: string, held: boolean, does: () => void) {
    Text(name).fontFamily(FONT).fontSize(16).fontWeight(FontWeight.Medium).fontColor(held ? $r('app.color.on_there') : Color.White).textAlign(TextAlign.Center).maxLines(1)
      .constraintSize({ minWidth: 48 }).height(48).padding({ left: 12, right: 12 }).borderRadius(12).backgroundColor(held ? $r('app.color.there') : '#272C54')
      .onClick(() => does())
  }

  @Builder
  hold(name: string, bit: number) {
    this.oneKey(name, (this.with & bit) !== 0, () => {
      this.with = this.with ^ bit;
    })
  }

  /** What is typed goes there at once. Computers need more keys than the keyboard of a phone has. */
  @Builder
  keys() {
    Column() {
      TextInput({ text: FILLER })
        .width(1).height(1).opacity(0.01).defaultFocus(true).enableKeyboardOnFocus(true).enablePreviewText(false).enableAutoFill(false)
        .onAppear(() => this.getUIContext().getFocusController().requestFocus('typing'))
        .id('typing')
        .onWillInsert((i: InsertValue) => {
          this.write(i.insertValue);
          return false;
        })
        .onWillDelete(() => {
          this.press(Keys.backspace);
          return false;
        })
        .onSubmit((_: EnterKeyType, e: SubmitEvent) => {
          e.keepEditableState();
          this.press(Keys.enter);
        })
      Scroll() {
        Row({ space: 6 }) {
          Round({ icon: $r('app.media.close'), label: say("Done"), ink: Color.White, does: () => {
            this.typing = false;
          } })
          if (!this.phone) {
            this.oneKey('Esc', false, () => this.press(Keys.escape))
            this.oneKey('Tab', false, () => this.press(Keys.tab))
            this.hold('Ctrl', 2)
            this.hold('Alt', 4)
            this.hold('Shift', 1)
            this.oneKey('←', false, () => this.press(Keys.left))
            this.oneKey('↑', false, () => this.press(Keys.up))
            this.oneKey('↓', false, () => this.press(Keys.down))
            this.oneKey('→', false, () => this.press(Keys.right))
            this.oneKey('Del', false, () => this.press(Keys.remove))
          }
        }
        .padding(6)
      }
      .scrollable(ScrollDirection.Horizontal)
      .scrollBar(BarState.Off)
    }
    .width('100%')
    .backgroundColor('#0D1022')
  }

  build() {
    Stack({ alignContent: Alignment.Bottom }) {
      Stack() {
        XComponent({ type: XComponentType.SURFACE, controller: this.place })
          .width(this.glass.wide === 0 ? '100%' : this.glass.wide)
          .height(this.glass.high === 0 ? '100%' : this.glass.high)
          .offset({ x: this.glass.x, y: this.glass.y })
          .hitTestBehavior(HitTestMode.None)
        // It is drawn here, so that it never has to wait for a picture. As large as it is there, but never
        // too small to be found.
        if (this.sight.shape !== null && this.glass.wide > 0) {
          Image(`data:image/png;base64,${this.sight.shape.png}`)
            .width(this.sight.shape.width * this.much).height(this.sight.shape.height * this.much)
            .offset({
              x: this.glass.x + (this.sight.x - 0.5) * this.glass.wide + (this.sight.shape.width / 2 - this.sight.shape.x) * this.much,
              y: this.glass.y + (this.sight.y - 0.5) * this.glass.high + (this.sight.shape.height / 2 - this.sight.shape.y) * this.much
            })
            .hitTestBehavior(HitTestMode.None)
        }
      }
      .width('100%')
      .height('100%')
      .clip(true)
      .onAreaChange((_: Area, now: Area) => this.glass.size(Number(now.width), Number(now.height), this.sight.width, this.sight.height))
      .onTouch((e: TouchEvent) => this.fingers(e))
      .onMouse((e: MouseEvent) => this.mouse(e))
      .accessibilityText(this.sight.camera ? say("{}'s camera", this.name) : say("{}'s screen", this.name))

      if (this.sight.width === 0) {
        this.words(say("Waiting for {}", this.name), this.sight.offered ? '' : this.sight.camera ? say("Agree there to see through its camera.") : say("Agree there to see its screen here."), say("Cancel"))
      } else if (this.sight.quiet) {
        this.words(say("{} is out of reach", this.name), say("It goes on by itself as soon as the link is back."), say("Stop looking"))
      } else if (this.typing) {
        this.keys()
      } else if (this.bar) {
        this.controls()
      } else if (this.sight.used) {
        // A finger on the picture is one on that device, so this is the way back.
        Row() {
          Round({ icon: $r('app.media.more'), label: say("More for {}", this.name), ink: $r('app.color.on_there'), fill: $r('app.color.there'), does: () => {
            this.bar = true;
            this.soon();
          } })
        }
        .justifyContent(FlexAlign.End)
        .width('100%')
        .padding(12)
        .hitTestBehavior(HitTestMode.Transparent)
      }
    }
    .width('100%')
    .height('100%')
    .backgroundColor('#101326')
  }

  @Computed
  get much(): number {
    return Math.max(this.glass.fits * this.glass.zoom, 0.7);
  }
}
