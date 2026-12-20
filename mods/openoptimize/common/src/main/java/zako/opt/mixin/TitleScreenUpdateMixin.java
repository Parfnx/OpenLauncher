package zako.opt.mixin;

import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.screens.TitleScreen;
import net.minecraft.network.chat.Component;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import zako.opt.ZakoOptConfig;
import zako.opt.ZakoOptScreen;
import zako.opt.bench.Bench;
import zako.opt.update.UpdateCheck;
import zako.opt.update.UpdateUi;

@Mixin(TitleScreen.class)
public abstract class TitleScreenUpdateMixin extends Screen {
	protected TitleScreenUpdateMixin(Component title) {
		super(title);
	}

	@Inject(method = "init", at = @At("RETURN"))
	private void zakoopt$updateCheck(CallbackInfo ci) {
		UpdateCheck.start();
		TitleScreen self = (TitleScreen) (Object) this;
		this.addRenderableWidget(
				Button.builder(Component.literal("OpenOptimize"), btn -> Bench.confirm(self))
						.bounds(8, 8, 98, 20)
						.build()
		);
		this.addRenderableWidget(
				Button.builder(Component.literal("⚙"), btn -> UpdateUi.setScreen(new ZakoOptScreen(self)))
						.bounds(110, 8, 22, 20)
						.build()
		);
	}

	@Inject(method = "tick", at = @At("HEAD"))
	private void zakoopt$offerUpdate(CallbackInfo ci) {
		if (!ZakoOptConfig.welcomed) {
			ZakoOptConfig.welcomed = true;
			ZakoOptConfig.save();
			Bench.welcome((TitleScreen) (Object) this);
			return;
		}
		UpdateCheck.offer((TitleScreen) (Object) this);
	}
}
