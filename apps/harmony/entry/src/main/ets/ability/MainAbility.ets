import { AbilityConstant, Configuration, UIAbility, Want } from '@kit.AbilityKit';
import { window } from '@kit.ArkUI';
import { wunoo } from '../parts/Wunoo';

export default class MainAbility extends UIAbility {
  onCreate(want: Want, _: AbilityConstant.LaunchParam): void {
    this.link(want);
    wunoo.lettersAre(this.context.config.fontSizeScale);
    wunoo.start(this.context);
  }

  onConfigurationUpdate(now: Configuration): void {
    wunoo.lettersAre(now.fontSizeScale);
  }

  onNewWant(want: Want, _: AbilityConstant.LaunchParam): void {
    this.link(want);
  }

  /** The code that a computer shows leads here, whatever reads it. */
  private link(want: Want): void {
    if (want.uri !== undefined && want.uri.startsWith('wunoo:')) {
      wunoo.pairWith(want.uri);
    }
  }

  onWindowStageCreate(stage: window.WindowStage): void {
    stage.loadContent('pages/Index').catch((e: Error) => console.error(`no page: ${e.message}`));
  }

  onForeground(): void {
    wunoo.see(true);
  }

  onBackground(): void {
    wunoo.see(false);
  }

  onDestroy(): void {
    wunoo.end();
  }
}
