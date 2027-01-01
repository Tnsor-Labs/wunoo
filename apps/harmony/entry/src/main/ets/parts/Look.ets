// What every page is made of. Cobalt is this device, marigold any other. The colours are in the folder
// "resources", for light and dark, and come from colours.rs in the core.

import { wunoo } from './Wunoo';

export const FONT: string = 'Familjen';

/** For what is less important. */
export function quiet(): ResourceColor {
  return wunoo.strong ? $r('app.color.ink') : $r('app.color.muted');
}

/** An edge in the colour of the words, for those who want strong contrast. */
export function rim(radius: number, ink: ResourceColor = $r('app.color.ink')): BorderOptions {
  return { width: wunoo.strong ? 1 : 0, color: ink, radius: radius };
}

/** A word in a full round shape. With two lines it is higher, and nothing is cut. */
@ComponentV2
export struct Pill {
  @Param text: string = '';
  @Param fill: ResourceColor = $r('app.color.raised');
  @Param ink: ResourceColor = $r('app.color.ink');
  @Param wide: boolean = false;
  @Param can: boolean = true;
  @Event does: () => void = () => {
  };

  build() {
    Button({ type: ButtonType.Normal, stateEffect: true }) {
      Text(this.text).fontFamily(FONT).fontSize(16).fontWeight(FontWeight.Medium).fontColor(this.ink).maxLines(2)
        .textAlign(TextAlign.Center).padding({ left: 20, right: 20, top: 8, bottom: 8 })
    }
    .constraintSize({ minHeight: 48 })
    .border(rim(24, this.ink))
    .width(this.wide ? '100%' : 'auto')
    .backgroundColor(this.fill)
    .enabled(this.can)
    .onClick(() => this.does())
  }
}

/** A sign to press. `label` is what a screen reader says. */
@ComponentV2
export struct Round {
  @Param icon: Resource = $r('app.media.more');
  @Param label: string = '';
  @Param ink: ResourceColor = $r('app.color.ink');
  @Param fill: ResourceColor = Color.Transparent;
  @Event does: () => void = () => {
  };

  build() {
    Button({ type: ButtonType.Circle, stateEffect: true }) {
      Image(this.icon).width(24).height(24).fillColor(this.ink)
    }
    .width(48)
    .height(48)
    .border(rim(24, this.ink))
    .backgroundColor(this.fill)
    .accessibilityText(this.label)
    .onClick(() => this.does())
  }
}
