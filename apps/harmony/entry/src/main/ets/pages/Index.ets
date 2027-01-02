import { KeyboardAvoidMode } from '@kit.ArkUI';
import { deviceInfo, pasteboard } from '@kit.BasicServicesKit';
import { FONT, Pill, quiet, rim, Round } from '../parts/Look';
import { Call, Chat, Chats } from '../parts/News';
import { say } from '../parts/Say';
import { SightView } from '../parts/SightView';
import { Entry, Line, Peer, Player, Told } from '../parts/Told';
import { amount, Folder, isOver, placeOf, wunoo, Wunoo } from '../parts/Wunoo';

// These cannot come from another file.
@Extend(Text)
function big() {
  .fontFamily(FONT)
  .fontSize(22)
  .fontWeight(FontWeight.Bold)
  .fontColor($r('app.color.ink'))
  .maxLines(2)
  .textOverflow({ overflow: TextOverflow.Ellipsis })
}

@Extend(Text)
function plain() {
  .fontFamily(FONT)
  .fontSize(16)
  .fontColor($r('app.color.ink'))
}

@Extend(Text)
function small() {
  .fontFamily(FONT)
  .fontSize(14)
  .fontColor(quiet())
}

function kindIcon(kind: string): Resource {
  switch (kind) {
    case 'phone':
      return $r('app.media.phone');
    case 'tablet':
      return $r('app.media.tablet');
    case 'laptop':
      return $r('app.media.laptop');
    default:
      return $r('app.media.desktop');
  }
}

function about(d: Peer): string {
  if (d.status !== 'connected') {
    return say("Out of reach");
  }
  const how = d.battery === null ? say("Connected") : `${d.battery} %`;
  return d.outside ? `${how}, ${say("Through the internet").toLowerCase()}` : how;
}

/** Another device, and what it plays. */
@ComponentV2
struct DeviceCard {
  @Param @Require device: Peer;
  @Local w: Wunoo = wunoo;
  @Local more: boolean = false;

  @Computed
  get here(): boolean {
    return this.device.status === 'connected';
  }

  @Computed
  get player(): Player | undefined {
    return this.here ? this.w.plays.get(this.device.id)?.[0] : undefined;
  }

  /** What its cover lends. */
  @Computed
  get card(): string[] {
    return this.w.cardOf(this.player?.art);
  }

  @Computed
  get ink(): ResourceColor {
    return this.card.length > 0 ? Color.White : this.here ? $r('app.color.on_there') : $r('app.color.ink');
  }

  @Builder
  ways() {
    if (this.here) {
      // The rest of what can be done with it.
      Round({ icon: this.more ? $r('app.media.collapse') : $r('app.media.expand'), label: say("More for {}", this.device.name), ink: this.ink, does: () => {
        this.more = !this.more;
      } })
      Round({ icon: $r('app.media.see'), label: say("See the screen of {}", this.device.name), ink: this.ink, does: () => this.w.look(this.device.id, false) })
    }
    // What is sent to one that is not here goes once it is.
    Round({ icon: $r('app.media.up'), label: say("Send files to {}", this.device.name), ink: this.ink, does: () => {
      this.w.sendFiles(this.device);
    } })
  }

  @Builder
  playing(p: Player) {
    Row({ space: 14 }) {
      if (p.art !== null) {
        Image(`data:image/png;base64,${p.art}`).width(60).height(60).borderRadius(14).objectFit(ImageFit.Cover)
      }
      Column({ space: 2 }) {
        Text(p.title === '' ? p.app : p.title).plain().fontWeight(FontWeight.Medium).fontColor(this.ink)
          .maxLines(this.w.large ? 4 : 2).textOverflow({ overflow: TextOverflow.Ellipsis })
        Text([p.artist, p.app].filter(t => t !== '').join(', ')).small().fontColor(this.ink)
          .maxLines(this.w.large ? 2 : 1).textOverflow({ overflow: TextOverflow.Ellipsis })
      }
      .alignItems(HorizontalAlign.Start)
      .layoutWeight(1)

      Round({
        icon: p.playing ? $r('app.media.pause') : $r('app.media.play'),
        label: p.playing ? say("Pause") : say("Play"),
        ink: this.card.length > 0 ? this.card[0] : $r('app.color.there'),
        fill: this.ink,
        does: () => this.w.control(this.device.id, p, 'play_pause')
      })
    }
    .width('100%')

    Row({ space: 8 }) {
      if (p.can_previous) {
        Round({ icon: $r('app.media.previous'), label: say("Previous"), ink: this.ink, does: () => this.w.control(this.device.id, p, 'previous') })
      }
      if (p.can_next) {
        Round({ icon: $r('app.media.next'), label: say("Next"), ink: this.ink, does: () => this.w.control(this.device.id, p, 'next') })
      }
      // It comes to this device, so it has its colour.
      Row() {
        Pill({ text: say("Continue here"), fill: $r('app.color.here'), ink: $r('app.color.on_here'), wide: true, does: () => this.w.continueHere(this.device.id, p) })
      }
      .layoutWeight(1)
    }
    .width('100%')
  }

  build() {
    Column({ space: 12 }) {
      Row({ space: 12 }) {
        Image(kindIcon(this.device.kind)).width(26).height(26).fillColor(this.ink)
        Column() {
          Text(this.device.name).big().fontColor(this.ink)
          Text(about(this.device)).small().fontColor(this.ink)
        }
        .alignItems(HorizontalAlign.Start)
        .layoutWeight(1)

        if (!this.w.large) {
          this.ways()
        }
      }
      .width('100%')

      // A name in large letters needs all of the width.
      if (this.w.large) {
        Row({ space: 12 }) {
          this.ways()
        }
        .justifyContent(FlexAlign.Start)
        .width('100%')
      }

      if (this.more && this.here) {
        Row({ space: 8 }) {
          if (this.device.camera) {
            Round({ icon: $r('app.media.camera'), label: say("See through the camera of {}", this.device.name), ink: this.ink, does: () => this.w.look(this.device.id, true) })
          }
          Round({ icon: $r('app.media.bell'), label: say("Ring {}", this.device.name), ink: this.ink, does: () => this.w.ring(this.device.id) })
        }
        .justifyContent(FlexAlign.Start)
        .width('100%')
        // What plays there can also go on on a third one.
        if (this.player !== undefined) {
          ForEach(this.w.online.filter(p => p.id !== this.device.id), (to: Peer) => {
            Pill({ text: say("Continue on {}", to.name), fill: $r('app.color.raised'), ink: $r('app.color.ink'), wide: true, does: () => {
              if (this.player !== undefined) {
                this.w.pass(this.device.id, this.player, to.id);
              }
              this.more = false;
            } })
          }, (to: Peer) => to.id)
        }
      }
      if (this.player !== undefined) {
        this.playing(this.player)
      }
    }
    .width('100%')
    .padding({ left: 18, right: 12, top: 12, bottom: 12 })
    .border(rim(28))
    .linearGradient({ angle: 180, colors: [[this.fill(0), 0], [this.fill(1), 1]] })
  }

  private fill(at: number): ResourceColor {
    return this.card.length > 1 ? this.card[at] : this.here ? $r('app.color.there') : $r('app.color.surface');
  }
}

/** Somebody calls on another phone. */
@ComponentV2
struct CallCard {
  @Param @Require call: Call;
  @Local w: Wunoo = wunoo;

  @Builder
  answer() {
    Pill({ text: say("Answer there"), fill: $r('app.color.on_there'), ink: $r('app.color.there'), wide: true, does: () => {
      this.w.trySend(this.call.peer, { t: 'call_answer' });
    } })
  }

  @Builder
  silence() {
    Round({ icon: $r('app.media.silence'), label: say("Silence"), ink: $r('app.color.on_there'), does: () => {
      this.w.trySend(this.call.peer, { t: 'call_silence' });
    } })
  }

  @Builder
  end() {
    Pill({ text: this.call.rings ? say("Decline") : say("Hang up"), fill: '#242A1C00', ink: $r('app.color.on_there'), wide: true, does: () => {
      this.w.trySend(this.call.peer, { t: 'call_end' });
    } })
  }

  build() {
    Column({ space: 12 }) {
      Text(this.call.rings ? say("{} is calling", this.call.who) : this.call.who).big().fontColor($r('app.color.on_there'))
      Text(this.call.app === '' ? say("On {}", this.w.nameOf(this.call.peer)) : say("{} on {}", this.call.app, this.w.nameOf(this.call.peer))).small().fontColor($r('app.color.on_there'))
      if (this.w.large) {
        if (this.call.rings) {
          this.answer()
        }
        this.end()
        if (this.call.rings) {
          this.silence()
        }
      } else {
        Row({ space: 8 }) {
          if (this.call.rings) {
            Row() {
              this.answer()
            }
            .layoutWeight(1)

            this.silence()
          }
          Row() {
            this.end()
          }
          .layoutWeight(1)
        }
        .width('100%')
      }
    }
    .alignItems(HorizontalAlign.Start)
    .width('100%')
    .padding(18)
    .border(rim(28))
    .backgroundColor($r('app.color.there'))
  }
}

@ComponentV2
struct NowPage {
  @Local w: Wunoo = wunoo;
  @Param wide: boolean = false;

  @Builder
  own() {
    Column({ space: 12 }) {
      Row({ space: 12 }) {
        Image(kindIcon(deviceInfo.deviceType === '2in1' ? 'laptop' : deviceInfo.deviceType)).width(26).height(26).fillColor($r('app.color.on_here'))
        Text(this.w.name).big().fontColor($r('app.color.on_here')).layoutWeight(1)
      }
      .width('100%')

      Text(say("What plays on your other devices can go on here."))
        .plain().fontColor($r('app.color.on_here'))
      if (this.w.along !== null) {
        Row({ space: 12 }) {
          Text(say("Playing along with {}", this.w.nameOf(this.w.along.peer))).plain().fontColor($r('app.color.on_here')).layoutWeight(1)
          Pill({ text: say("Stop"), fill: $r('app.color.on_here'), ink: $r('app.color.here'), does: () => this.w.noLongerAlong() })
        }
        .width('100%')
      }
      // The system asks nobody if somebody presses this one.
      Row({ space: 8 }) {
        PasteButton({ text: PasteDescription.PASTE, buttonType: ButtonType.Capsule })
          .fontColor($r('app.color.here')).backgroundColor($r('app.color.on_here'))
          // If its word were cut, the system would no longer let it paste.
          .padding({ left: 20, right: 20, top: 14, bottom: 14 })
          .onClick(async (_: ClickEvent, result: PasteButtonOnClickResult) => {
            if (result !== PasteButtonOnClickResult.SUCCESS) {
              return;
            }
            const text = (await pasteboard.getSystemPasteboard().getData()).getPrimaryText();
            if (text === undefined || text === '') {
              return;
            }
            for (const p of this.w.online) {
              this.w.give(text, p);
            }
          })
      }
    }
    .alignItems(HorizontalAlign.Start)
    .width('100%')
    .padding(18)
    .border(rim(28))
    .backgroundColor($r('app.color.here'))
  }

  @Builder
  others() {
    Column({ space: 8 }) {
      ForEach(this.w.calls, (c: Call) => {
        CallCard({ call: c })
      }, (c: Call) => `${c.peer} ${c.who} ${c.rings}`)
      ForEach(this.w.paired, (d: Peer) => {
        DeviceCard({ device: d })
      }, (d: Peer) => `${d.id} ${d.status} ${d.name} ${d.battery} ${d.outside}`)
    }
  }

  build() {
    Scroll() {
      if (this.wide) {
        Row({ space: 8 }) {
          Column() {
            this.own()
          }.layoutWeight(1)

          Column() {
            this.others()
          }.layoutWeight(1)
        }
        .alignItems(VerticalAlign.Top)
        .constraintSize({ maxWidth: 1240 })
        .padding(12)
      } else {
        Column({ space: 8 }) {
          this.others()
          this.own()
        }
        .padding(12)
      }
    }
    .align(Alignment.Top)
    .width('100%')
    .height('100%')
  }
}

@ComponentV2
struct Face {
  @Param @Require chat: Chat;
  @Param side: number = 48;

  build() {
    if (this.chat.news.icon !== null) {
      Image(`data:image/png;base64,${this.chat.news.icon}`).width(this.side).height(this.side).borderRadius(this.side / 2).objectFit(ImageFit.Cover)
    } else {
      Text(this.chat.news.title.substring(0, 1).toUpperCase()).big().maxFontScale(1.3).fontColor($r('app.color.on_there')).textAlign(TextAlign.Center)
        .width(this.side).height(this.side).borderRadius(this.side / 2).backgroundColor($r('app.color.there'))
    }
  }
}

@ComponentV2
struct ChatView {
  @Param @Require chat: Chat;
  @Param back: boolean = true;
  @Local w: Wunoo = wunoo;
  @Local text: string = '';

  /**
   * What was written here has the colour of this device, what came the one of the others.
   * `edge`: it is not there yet, so it is only an outline, which is filled once it is.
   */
  @Builder
  bubble(text: string, who: string | null, edge: Resource | null) {
    Column() {
      Column({ space: 2 }) {
        if (who !== null && who !== this.chat.news.title) {
          Text(who).small().fontWeight(FontWeight.Medium).fontColor($r('app.color.on_there'))
        }
        Text(text).plain().fontColor(edge !== null ? $r('app.color.ink') : who === null ? $r('app.color.on_here') : $r('app.color.on_there')).copyOption(CopyOptions.LocalDevice)
      }
      .alignItems(HorizontalAlign.Start)
      .constraintSize({ maxWidth: '82%' })
      .padding({ left: 16, right: 16, top: 10, bottom: 10 })
      .borderRadius(20)
      .backgroundColor(edge !== null ? $r('app.color.surface') : who === null ? $r('app.color.here') : $r('app.color.there'))
      .border({ width: edge !== null ? 2 : 0, color: edge ?? Color.Transparent, radius: 20 })
    }
    .alignItems(who === null ? HorizontalAlign.End : HorizontalAlign.Start)
    .width('100%')
  }

  private say(text: string): void {
    this.w.chats.answer(this.chat, text.trim());
    this.text = '';
  }

  build() {
    Column() {
      Row({ space: 10 }) {
        if (this.back) {
          Round({ icon: $r('app.media.back'), label: say("Back"), does: () => this.w.chats.look('') })
        }
        Face({ chat: this.chat, side: 40 })
        Column() {
          Text(this.chat.news.title).plain().fontWeight(FontWeight.Medium).maxLines(this.w.large ? 2 : 1).textOverflow({ overflow: TextOverflow.Ellipsis })
          Text(say("{} on {}", this.chat.news.app, this.w.nameOf(this.chat.peer))).small().maxLines(this.w.large ? 2 : 1).textOverflow({ overflow: TextOverflow.Ellipsis })
        }
        .alignItems(HorizontalAlign.Start)
        .layoutWeight(1)
      }
      .width('100%')
      .padding({ left: 8, right: 12, top: 6, bottom: 6 })

      Scroll() {
        Column({ space: 6 }) {
          ForEach(this.chat.lines, (l: Line) => {
            this.bubble(l.text, l.sender, null)
          }, (l: Line, i: number) => `${i} ${l.text}`)
          ForEach(this.chat.sending, (t: string) => {
            this.bubble(t, null, $r('app.color.here_words'))
          }, (t: string, i: number) => `${i} ${t}`)
          if (this.chat.lost !== '') {
            this.bubble(this.chat.lost, null, $r('app.color.danger'))
            Pill({ text: say("Not sent") + '. ' + say("Send again"), ink: $r('app.color.danger'), does: () => this.w.chats.answer(this.chat, this.chat.lost) })
          }
        }
        .padding(12)
      }
      // The newest is what one came for.
      .initialOffset({ yOffset: '100%' })
      .align(Alignment.Top)
      .layoutWeight(1)

      if (this.chat.reply !== '') {
        Row({ space: 8 }) {
          TextArea({ text: $$this.text, placeholder: say("Message") }).fontFamily(FONT).fontSize(16).layoutWeight(1).constraintSize({ minHeight: 48, maxHeight: 140 })
            .border(rim(24)).backgroundColor($r('app.color.surface')).fontColor($r('app.color.ink'))
          Round({ icon: $r('app.media.arrow_up'), label: say("Send"), ink: $r('app.color.on_here'), fill: $r('app.color.here'), does: () => {
            if (this.text.trim() !== '') {
              this.say(this.text);
            }
          } })
        }
        .alignItems(VerticalAlign.Bottom)
        .width('100%')
        .padding(12)
      }
    }
    .width('100%')
    .height('100%')
  }
}

@ComponentV2
struct MessagesPage {
  @Param wide: boolean = false;
  @Local w: Wunoo = wunoo;
  @Local chats: Chats = wunoo.chats;

  @Computed
  get open(): Chat | undefined {
    return this.chats.all.find(c => c.id === this.chats.open);
  }

  @Builder
  note(title: string, text: string, does: string, on: boolean) {
    Column({ space: 10 }) {
      Text(title).big().maxLines(4).textAlign(TextAlign.Center)
      Text(text).plain().fontColor(quiet()).textAlign(TextAlign.Center)
      Pill({ text: does, fill: on ? $r('app.color.here') : $r('app.color.raised'), ink: on ? $r('app.color.on_here') : $r('app.color.ink'), does: () => this.w.setNews(on) })
    }
    .justifyContent(FlexAlign.Center)
    .constraintSize({ maxWidth: 480 })
    .padding(32)
    .height('100%')
  }

  @Builder
  list() {
    List() {
      ForEach(this.chats.all, (c: Chat) => {
        ListItem() {
          Row({ space: 14 }) {
            Face({ chat: c })
            Column({ space: 2 }) {
              Text(c.news.title).plain().fontWeight(FontWeight.Medium).maxLines(this.w.large ? 2 : 1).textOverflow({ overflow: TextOverflow.Ellipsis })
              Text(c.lost !== '' ? say("Not sent") + ': ' + c.lost : c.last).small()
                .fontColor(c.lost !== '' ? $r('app.color.danger') : c.fresh ? $r('app.color.ink') : quiet())
                .fontWeight(c.fresh ? FontWeight.Medium : FontWeight.Normal).maxLines(2).textOverflow({ overflow: TextOverflow.Ellipsis })
            }
            .alignItems(HorizontalAlign.Start)
            .layoutWeight(1)

            if (c.fresh) {
              Circle({ width: 10, height: 10 }).fill($r('app.color.there'))
            }
          }
          .width('100%')
          .padding(12)
          .border(rim(20, c.id === this.chats.open ? $r('app.color.ink') : Color.Transparent))
          .backgroundColor(c.id === this.chats.open ? $r('app.color.surface') : Color.Transparent)
          .onClick(() => this.chats.look(c.id))
        }
        .swipeAction({ end: () => {
          this.gone(c)
        } })
      }, (c: Chat) => c.id)
    }
    .padding(8)
    .width('100%')
    .height('100%')
  }

  @Builder
  gone(c: Chat) {
    Row() {
      Round({ icon: $r('app.media.close'), label: say("Dismiss"), ink: $r('app.color.danger'), does: () => this.chats.dismiss(c) })
    }
    .padding(12)
  }

  build() {
    Column() {
      if (!this.chats.on) {
        this.note(say("Messages of your other phones"), say("Read them here, and answer. They stay on that phone, and nothing of them is kept here."), say("Show"), true)
      } else if (this.chats.all.length === 0) {
        this.note(say("No messages"), this.w.online.length === 0 ? say("None of your devices is reachable right now.") : say("What comes in on your other devices is shown here."), say("Turn off"), false)
      } else if (this.wide) {
        Row() {
          Column() {
            this.list()
          }.width(320)

          Column() {
            if (this.open !== undefined) {
              ChatView({ chat: this.open, back: false })
            }
          }.layoutWeight(1)
        }
      } else if (this.open !== undefined) {
        ChatView({ chat: this.open })
      } else {
        this.list()
      }
    }
    .width('100%')
    .height('100%')
  }
}

@ComponentV2
struct TransferRow {
  @Param @Require t: Told;
  @Local w: Wunoo = wunoo;

  private hint(): string {
    const who = this.w.nameOf(this.t.peer ?? '');
    switch (this.t.state) {
      case 'waiting':
        return say("Starts when {} is back", who);
      case 'paused':
        return say("Paused, resumes by itself");
      case 'failed':
        return this.t.error ?? say("It did not work");
      case 'cancelled':
        return say("Cancelled");
      default:
        return this.t.outgoing === true ? say("To {}", who) : say("From {}", who);
    }
  }

  @Builder
  save() {
    Pill({ text: say("Save"), does: () => {
      this.w.save(this.t);
    } })
  }

  build() {
    Column({ space: 8 }) {
      this.row()
      if (this.w.large && this.saves) {
        this.save()
      }
    }
    .alignItems(HorizontalAlign.End)
    .width('100%')
    .padding({ top: 6, bottom: 6 })
  }

  /** It came from another device, and is here. */
  private get saves(): boolean {
    return this.t.state === 'done' && this.t.outgoing !== true;
  }

  @Builder
  row() {
    Row({ space: 14 }) {
      Image(this.t.outgoing === true ? $r('app.media.up') : $r('app.media.down')).width(20).height(20)
        .fillColor(this.t.outgoing === true ? $r('app.color.on_there') : $r('app.color.on_here'))
        .padding(10).borderRadius(14).backgroundColor(this.t.outgoing === true ? $r('app.color.there') : $r('app.color.here'))
      Column({ space: 4 }) {
        Text(this.t.title ?? '').plain().fontWeight(FontWeight.Medium).maxLines(this.w.large ? 2 : 1).textOverflow({ overflow: TextOverflow.Ellipsis })
        if (this.t.state === 'active') {
          Progress({ value: this.t.done ?? 0, total: Math.max(1, this.t.total ?? 1), type: ProgressType.Linear }).color($r('app.color.here_words'))
        }
        Text(this.hint()).small().fontColor(this.t.state === 'failed' ? $r('app.color.danger') : quiet())
      }
      .alignItems(HorizontalAlign.Start)
      .layoutWeight(1)

      if (!isOver(this.t)) {
        Round({ icon: $r('app.media.close'), label: say("Cancel"), does: () => this.w.cancel(this.t) })
      } else if (this.saves && !this.w.large) {
        this.save()
      }
    }
    .width('100%')
  }
}

/** What there is on another device. */
@ComponentV2
struct FolderView {
  @Param @Require folder: Folder;
  @Local w: Wunoo = wunoo;
  @Local find: string = '';

  private shortOf(e: Entry): string {
    return e.name.substring(e.name.lastIndexOf('/') + 1);
  }

  @Builder
  note(text: string) {
    Text(text).plain().fontColor(quiet()).textAlign(TextAlign.Center).padding(32).width('100%')
  }

  build() {
    Column() {
      Row({ space: 8 }) {
        Round({ icon: $r('app.media.back'), label: this.folder.path === '' && this.folder.find === '' ? say("Back to files") : say("Up one folder"), does: () => this.w.up() })
        Text(this.folder.path === '' ? this.w.nameOf(this.folder.on) : this.folder.path.substring(this.folder.path.lastIndexOf('/') + 1)).big().layoutWeight(1)
        if (this.w.large) {
          Round({ icon: $r('app.media.close'), label: say("Done"), does: () => {
            this.w.folder = null;
          } })
        } else {
          Pill({ text: say("Done"), does: () => {
            this.w.folder = null;
          } })
        }
      }
      .width('100%')
      .padding({ left: 8, right: 12, top: 8, bottom: 8 })

      Search({ value: $$this.find, placeholder: say("Find a file or folder") })
        .height(this.w.large ? 64 : 48).margin({ left: 12, right: 12 }).backgroundColor($r('app.color.surface')).fontColor($r('app.color.ink'))
        .onSubmit(() => this.w.browse(this.folder.on, this.folder.path, this.find.trim()))
      if (this.folder.problem !== '') {
        this.note(this.folder.problem)
      } else if (this.folder.entries === null) {
        LoadingProgress().width(40).height(40).color($r('app.color.here_words')).margin(32)
      } else if (this.folder.entries.length === 0) {
        this.note(this.folder.find === '' ? say("This folder is empty.") : say("No file or folder has “{}” in its name.", this.folder.find))
      } else {
        List() {
          LazyForEach(new Rows(this.folder.entries), (e: Entry) => {
            ListItem() {
              Row({ space: 14 }) {
                if ((this.w.previews.get(placeOf(this.folder, e)) ?? '') !== '') {
                  Image(`data:image/jpeg;base64,${this.w.previews.get(placeOf(this.folder, e))}`).width(44).height(44).borderRadius(14).objectFit(ImageFit.Cover)
                } else {
                  Image(e.folder ? $r('app.media.files') : $r('app.media.file')).width(20).height(20).padding(12).borderRadius(14)
                    .fillColor(e.folder ? $r('app.color.on_there') : $r('app.color.ink')).backgroundColor(e.folder ? $r('app.color.there') : $r('app.color.surface'))
                }
                Column() {
                  Text(this.shortOf(e)).plain().maxLines(this.w.large ? 2 : 1).textOverflow({ overflow: TextOverflow.Ellipsis })
                  if (!e.folder) {
                    Text(amount(e.size)).small()
                  }
                }
                .alignItems(HorizontalAlign.Start)
                .layoutWeight(1)

                if (!e.folder) {
                  Round({ icon: $r('app.media.down'), label: say("Get a copy of {}", this.shortOf(e)), does: () => this.w.fetch(e) })
                }
              }
              .width('100%')
              .constraintSize({ minHeight: 60 })
              .onClick(() => {
                if (e.folder) {
                  this.w.browse(this.folder.on, placeOf(this.folder, e), '');
                }
              })
            }
            .onAppear(() => this.w.preview(e))
          }, (e: Entry) => e.name)
          if (this.folder.more) {
            ListItem() {
              this.note(say("There is more like this. Add a word to narrow it down."))
            }
          }
        }
        .padding({ left: 18, right: 12 })
        .layoutWeight(1)
      }
    }
    .width('100%')
    .height('100%')
  }
}

/** Only what is in sight is made: a folder may hold thousands. */
class Rows implements IDataSource {
  private readonly all: Entry[];

  constructor(all: Entry[]) {
    this.all = all;
  }

  totalCount(): number {
    return this.all.length;
  }

  getData(at: number): Entry {
    return this.all[at];
  }

  registerDataChangeListener(): void {
    // It never changes: another folder has rows of its own.
  }

  unregisterDataChangeListener(): void {
    // See above.
  }
}

@ComponentV2
struct FilesPage {
  @Local w: Wunoo = wunoo;

  build() {
    // On a computer a name would be far from what can be done with it.
    Column() {
      Column() {
        if (this.w.folder !== null) {
          FolderView({ folder: this.w.folder })
        } else {
          this.own()
        }
      }
      .width('100%')
      .constraintSize({ maxWidth: 840 })
      .layoutWeight(1)
    }
    .width('100%')
    .height('100%')
  }

  @Builder
  own() {
    Column() {
      if (this.w.online.length > 0) {
        Scroll() {
          Row({ space: 8 }) {
            Text(say("Look through")).plain().fontColor(quiet())
            ForEach(this.w.online, (d: Peer) => {
              Pill({ text: d.name, does: () => this.w.browse(d.id, '', '') })
            }, (d: Peer) => d.id + d.name)
          }
          .padding({ left: 18, right: 18, top: 12 })
        }
        .scrollable(ScrollDirection.Horizontal)
        .scrollBar(BarState.Off)
        .align(Alignment.Start)
        .width('100%')
      }
      if (this.w.transfers.length === 0) {
        Column({ space: 8 }) {
          Text(say("Nothing sent yet")).big().textAlign(TextAlign.Center)
          Text(say("Press the arrow on a device to send files to it. What it sends you is here.")).plain().fontColor(quiet()).textAlign(TextAlign.Center)
        }
        .padding(32)
        .justifyContent(FlexAlign.Center)
        .layoutWeight(1)
      } else {
        // In some languages both do not fit beside each other.
        Flex({ wrap: FlexWrap.Wrap, justifyContent: FlexAlign.SpaceBetween, alignItems: ItemAlign.Center }) {
          Text(say("Transfers")).big()
          Pill({ text: say("Clear finished"), does: () => this.w.clear() })
        }
        .width('100%')
        .padding(18)

        List() {
          ForEach(this.w.transfers, (t: Told) => {
            ListItem() {
              TransferRow({ t: t })
            }
          }, (t: Told) => `${t.id} ${t.state} ${t.done}`)
        }
        .padding({ left: 18, right: 18 })
        .layoutWeight(1)
      }
    }
    .width('100%')
    .height('100%')
  }
}

@ComponentV2
struct DevicesPage {
  @Local w: Wunoo = wunoo;
  /** There is no other device yet, and maybe nobody knows what this is. */
  @Param first: boolean = false;
  @Local typed: string = '';
  @Local types: boolean = false;
  /** The one that is asked about once more before it is removed. */
  @Local sure: string = '';

  @Builder
  part(title: string) {
    Text(title).fontFamily(FONT).fontSize(18).fontWeight(FontWeight.Bold).fontColor($r('app.color.ink')).margin({ top: 12 })
  }

  @Builder
  joins(d: Peer) {
    Pill({ text: say("Pair"), fill: $r('app.color.on_there'), ink: $r('app.color.there'), can: !this.w.pairs, does: () => this.w.pair(d) })
  }

  @Builder
  leaves(d: Peer) {
    Pill({ text: this.sure === d.id ? say("From all your devices?") : say("Remove"), ink: $r('app.color.danger'), does: () => {
      if (this.sure === d.id) {
        this.w.unpair(d);
      } else {
        this.sure = d.id;
      }
    } })
  }

  build() {
    Scroll() {
      Column({ space: 12 }) {
        if (this.first) {
          Text(say("All your devices, together as one")).fontFamily(FONT).fontSize(30).fontWeight(FontWeight.Bold).fontColor($r('app.color.ink'))
            .margin({ top: 12 })
          // With very large letters the first thing to do would be far below.
          if (!this.w.large && this.w.link === '') {
            Text(say("Go on with a video, answer a message, take a call or send a file on whichever of them is in front of you. They talk to each other directly, without a cloud."))
              .plain().fontColor(quiet())
          }
        } else {
          Text(say("Add a device")).big()
        }
        if (this.w.wrong !== '') {
          Text(this.w.wrong).plain().fontColor($r('app.color.danger'))
        }
        // The quickest way, so it comes before the code. The others are yellow, here as everywhere.
        if (this.w.nearby.length > 0) {
          this.part(say("On this network"))
          ForEach(this.w.nearby, (d: Peer) => {
            Column({ space: 8 }) {
              Row({ space: 12 }) {
                Image(kindIcon(d.kind)).width(24).height(24).fillColor($r('app.color.on_there'))
                Text(d.name).plain().fontWeight(FontWeight.Medium).fontColor($r('app.color.on_there')).layoutWeight(1)
                if (!this.w.large) {
                  this.joins(d)
                }
              }
              .width('100%')

              if (this.w.large) {
                this.joins(d)
              }
            }
            .alignItems(HorizontalAlign.End)
            .width('100%')
            .padding({ left: 18, top: 10, right: 10, bottom: 10 })
            .border(rim(24, $r('app.color.on_there')))
            .backgroundColor($r('app.color.there'))
          }, (d: Peer) => d.id + d.name)
        }
        Column({ space: 12 }) {
          if (this.w.link === '') {
            Text(say("Open Wunoo on the other device, and it appears here. Or let a phone scan a code.")).plain().fontColor($r('app.color.on_here'))
            Pill({ text: say("Show my code"), fill: $r('app.color.on_here'), ink: $r('app.color.here'), wide: true, can: !this.w.pairs, does: () => this.w.makeLink() })
          } else {
            QRCode(this.w.link).width(240).height(240).color('#101326').backgroundColor(Color.White).padding(16).borderRadius(20)
            Text(say("Open Wunoo on the other device, choose “Scan the code” and point it at this one. It joins all the devices you already have."))
              .plain().fontColor($r('app.color.on_here'))
            Pill({ text: say("Done"), fill: $r('app.color.on_here'), ink: $r('app.color.here'), does: () => this.w.closeLink() })
          }
        }
        .width('100%')
        .padding(18)
        .border(rim(28, $r('app.color.on_here')))
        .backgroundColor($r('app.color.here'))
        if (this.types) {
          Text(say("Pairing with another computer? Enter its address or paste its link.")).plain().fontColor(quiet())
          TextInput({ text: $$this.typed, placeholder: '192.168.1.20, wunoo://…' })
            .fontFamily(FONT).height(this.w.large ? 64 : 52).backgroundColor($r('app.color.surface')).fontColor($r('app.color.ink'))
            .onSubmit(() => this.w.pairWith(this.typed))
          Pill({ text: say("Connect"), can: this.typed.trim() !== '', wide: true, does: () => this.w.pairWith(this.typed) })
        } else {
          Pill({ text: say("Enter an address"), does: () => {
            this.types = true;
          } })
        }
        if (this.w.paired.length > 0) {
          this.part(say("Your devices"))
          ForEach(this.w.paired, (d: Peer) => {
            Column({ space: 8 }) {
              Row({ space: 12 }) {
                Image(kindIcon(d.kind)).width(24).height(24).fillColor($r('app.color.ink'))
                Column() {
                  Text(d.name).plain().fontWeight(FontWeight.Medium)
                  Text(about(d)).small()
                }
                .alignItems(HorizontalAlign.Start)
                .layoutWeight(1)

                if (!this.w.large && this.sure !== d.id) {
                  this.leaves(d)
                }
              }
              .width('100%')

              // The question is long, and is not where one has just pressed.
              if (this.w.large || this.sure === d.id) {
                this.leaves(d)
              }
            }
            .alignItems(HorizontalAlign.End)
            .width('100%')
          }, (d: Peer) => d.id + d.name + d.status + d.outside)
        }
        this.part(say("This device"))
        TextInput({ text: this.w.name }).fontFamily(FONT).height(this.w.large ? 64 : 52).backgroundColor($r('app.color.surface')).fontColor($r('app.color.ink'))
          .accessibilityText(say("Name shown on your other devices"))
          .onChange((t: string) => this.w.rename(t))
        Row() {
          Text(say("What is copied elsewhere can be pasted here")).plain().layoutWeight(1)
          Toggle({ type: ToggleType.Switch, isOn: this.w.pastes }).selectedColor($r('app.color.here')).accessibilityText(say("What is copied elsewhere can be pasted here"))
            .onChange((on: boolean) => this.w.setPastes(on))
        }
        .width('100%')
        Row() {
          Column() {
            Text(say("Reach them from anywhere")).plain()
            Text(say("Goes on through the internet when you are not at home, if a computer there has the same switch on. The two find each other in a public directory, and only they can read what it says there. Uses mobile data, and a little more of the battery.")).small()
          }
          .alignItems(HorizontalAlign.Start)
          .layoutWeight(1)
          Toggle({ type: ToggleType.Switch, isOn: this.w.anywhere }).selectedColor($r('app.color.here')).accessibilityText(say("Reach them from anywhere"))
            .onChange((on: boolean) => this.w.setAnywhere(on))
        }
        .width('100%')
        Row() {
          Text(say("Colors from the cover")).plain().layoutWeight(1)
          Toggle({ type: ToggleType.Switch, isOn: this.w.covers }).selectedColor($r('app.color.here')).accessibilityText(say("Colors from the cover"))
            .onChange((on: boolean) => this.w.setCovers(on))
        }
        .width('100%')
        Row() {
          Text(say("Strong contrast")).plain().layoutWeight(1)
          Toggle({ type: ToggleType.Switch, isOn: this.w.strong }).selectedColor($r('app.color.here')).accessibilityText(say("Strong contrast"))
            .onChange((on: boolean) => this.w.setStrong(on))
        }
        .width('100%')
      }
      .alignItems(HorizontalAlign.Start)
      .constraintSize({ maxWidth: 640 })
      .padding(18)
    }
    .align(Alignment.Top)
    .width('100%')
    .height('100%')
  }
}

@Entry
@ComponentV2
struct Index {
  @Local w: Wunoo = wunoo;
  @Local page: number = 0;
  @Local wide: boolean = false;

  aboutToAppear(): void {
    this.getUIContext().getFont().registerFont({ familyName: FONT, familySrc: $rawfile('FamiljenGrotesk.ttf') });
    this.getUIContext().setKeyboardAvoidMode(KeyboardAvoidMode.RESIZE);
  }

  @Builder
  tab(icon: Resource, text: string, at: number) {
    Column({ space: 4 }) {
      Image(icon).width(24).height(24).fillColor(this.page === at ? $r('app.color.here_words') : quiet())
      Text(at === 1 && this.w.chats.fresh > 0 ? `${text} (${this.w.chats.fresh})` : text).fontFamily(FONT).fontSize(13).fontWeight(FontWeight.Medium).fontColor(this.page === at ? $r('app.color.here_words') : quiet())
        // Held for a moment, the system shows it large.
        .maxLines(1).minFontSize(10).maxFontSize(13).maxFontScale(1.15)
    }
    .justifyContent(FlexAlign.Center)
    .width('100%')
    .height(64)
  }

  /** What nobody may miss lies over the page. */
  @Builder
  sheet(title: string, text: string, yes: string, no: string, onYes: () => void, onNo: () => void) {
    Column({ space: 16 }) {
      Text(title).fontFamily(FONT).fontSize(24).fontWeight(FontWeight.Bold).fontColor($r('app.color.ink')).textAlign(TextAlign.Center)
      if (text !== '') {
        Text(text).plain().textAlign(TextAlign.Center)
      }
      Pill({ text: yes, fill: $r('app.color.here'), ink: $r('app.color.on_here'), wide: true, does: () => onYes() })
      if (no !== '') {
        Pill({ text: no, wide: true, does: () => onNo() })
      }
    }
    .constraintSize({ maxWidth: 440 })
    .padding(24)
    .margin(16)
    .border(rim(28))
    .backgroundColor($r('app.color.surface'))
  }

  build() {
    Stack() {
      if (this.w.alone) {
        // Nothing else has anything to show yet.
        DevicesPage({ first: true })
          .onAppear(() => {
            this.page = 0;
          })
      } else {
        Tabs({ barPosition: this.wide ? BarPosition.Start : BarPosition.End, index: this.page }) {
          TabContent() {
            NowPage({ wide: this.wide })
          }.tabBar(this.tab($r('app.media.now'), say("Now"), 0))

          TabContent() {
            MessagesPage({ wide: this.wide })
          }.tabBar(this.tab($r('app.media.message'), say("Messages"), 1))

          TabContent() {
            FilesPage()
          }.tabBar(this.tab($r('app.media.files'), say("Files"), 2))

          TabContent() {
            DevicesPage()
          }.tabBar(this.tab($r('app.media.devices'), say("Devices"), 3))
        }
        .vertical(this.wide)
        .barWidth(this.wide ? 96 : '100%')
        .barHeight(this.wide ? 320 : 64)
        .onChange((to: number) => {
          this.page = to;
        })
      }

      if (this.w.toast !== '') {
        Text(this.w.toast).fontFamily(FONT).fontSize(16).fontColor($r('app.color.ground')).backgroundColor($r('app.color.ink'))
          .padding({ left: 20, right: 20, top: 12, bottom: 12 }).borderRadius(24).margin({ left: 16, right: 16, bottom: 84 })
          .onClick(() => {
            this.w.toast = '';
          })
          .transition(TransitionEffect.OPACITY.animation({ duration: 200 }))
      }
      if (this.w.sight !== null) {
        SightView({ sight: this.w.sight })
      }
      if (this.w.code !== null || this.w.arrival !== null || this.w.rings !== '' || this.w.offered !== null) {
        Column() {
          if (this.w.rings !== '') {
            this.sheet(say("Here I am"), say("{} is looking for this device", this.w.nameOf(this.w.rings)), say("Found it"), '', () => this.w.found(), () => {
            })
          } else if (this.w.code !== null) {
            this.sheet(this.w.code.code, say("Does {} show the same number?", this.w.code.name), say("They match"), say("They don't"),
              () => this.w.confirm(true), () => this.w.confirm(false))
          } else if (this.w.offered !== null) {
            this.sheet(this.w.offered.monitor === true ? say("Second monitor of {}", this.w.nameOf(this.w.offeredBy)) : say("{} shows you its screen", this.w.nameOf(this.w.offeredBy)),
              '', say("Show it here"), say("Not now"), () => this.w.answerOffer(true), () => this.w.answerOffer(false))
          } else if (this.w.arrival !== null) {
            this.sheet(this.w.arrival.item.title === '' ? say("Open the link") : this.w.arrival.item.title, say("From {}", this.w.nameOf(this.w.arrival.from)),
              say("Continue here"), say("Not now"), () => {
                if (this.w.arrival !== null) {
                  this.w.open(this.w.arrival);
                }
              }, () => {
                this.w.arrival = null;
              })
          }
        }
        .justifyContent(FlexAlign.Center)
        .width('100%')
        .height('100%')
        .backgroundColor('#99101326')
        .onClick(() => {
          // What lies below is not to be pressed meanwhile.
        })
      }
    }
    .alignContent(Alignment.Bottom)
    .width('100%')
    .height('100%')
    .backgroundColor($r('app.color.ground'))
    .onAreaChange((_: Area, now: Area) => {
      this.wide = Number(now.width) >= 700;
    })
  }
}
