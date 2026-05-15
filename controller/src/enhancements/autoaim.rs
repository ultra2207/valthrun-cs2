use anyhow::Context;
use cs2::{
    CEntityIdentityEx,
    ClassNameCache,
    CS2Model,
    LocalCameraControllerTarget,
    MouseState,
    PlayerPawnState,
    StateCS2Memory,
    StateEntityList,
    StateLocalPlayerController,
    StatePawnInfo,
    StatePawnModelInfo,
};
use overlay::UnicodeTextRenderer;
use crate::human_mouse::{HumanMouseController, MousePoint, TrajectoryRequest};

use super::Enhancement;
use crate::{
    settings::AppSettings,
    view::ViewController,
    UpdateContext,
};

pub struct AutoAim {
    last_aim_time: std::time::Instant,
    mouse_controller: Option<HumanMouseController>,
}

impl AutoAim {
    pub fn new() -> Self {
        Self {
            last_aim_time: std::time::Instant::now(),
            mouse_controller: None,
        }
    }

    fn mouse_controller(&mut self) -> Option<&HumanMouseController> {
        if self.mouse_controller.is_none() {
            match HumanMouseController::new() {
                Ok(controller) => {
                    self.mouse_controller = Some(controller);
                }
                Err(err) => {
                    log::error!("failed to start HumanMoveMouse bridge: {:#}", err);
                    return None;
                }
            }
        }

        self.mouse_controller.as_ref()
    }

    fn find_best_target(
        &self,
        ctx: &UpdateContext,
        settings: &AppSettings,
    ) -> anyhow::Result<Option<AimTarget>> {
        let entities = ctx.states.resolve::<StateEntityList>(())?;
        let class_name_cache = ctx.states.resolve::<ClassNameCache>(())?;
        let memory = ctx.states.resolve::<StateCS2Memory>(())?;
        let view = ctx.states.resolve::<ViewController>(())?;

        let local_player_controller = ctx.states.resolve::<StateLocalPlayerController>(())?;
        let Some(local_player_controller) =
            local_player_controller.instance.value_reference(memory.view_arc())
        else {
            return Ok(None);
        };

        let local_team = local_player_controller.m_iPendingTeamNum()?;
        let view_target = ctx.states.resolve::<LocalCameraControllerTarget>(())?;
        let view_target_entity_id = match &view_target.target_entity_id {
            Some(value) => *value,
            None => return Ok(None),
        };

        let mut best_target: Option<AimTarget> = None;
        let mut best_distance = f32::MAX;

        // Get screen center for distance calculation
        let screen_center = [
            view.screen_bounds.x / 2.0,
            view.screen_bounds.y / 2.0,
        ];

        for entity_identity in entities.entities() {
            if entity_identity.handle::<()>()?.get_entity_index() == view_target_entity_id {
                continue;
            }

            let entity_class = class_name_cache.lookup(&entity_identity.entity_class_info()?)?;
            if !entity_class
                .map(|name| *name == "C_CSPlayerPawn")
                .unwrap_or(false)
            {
                continue;
            }

            // Check if alive
            let pawn_state = ctx
                .states
                .resolve::<PlayerPawnState>(entity_identity.handle()?)?;
            if *pawn_state != PlayerPawnState::Alive {
                continue;
            }

            let pawn_info = ctx
                .states
                .resolve::<StatePawnInfo>(entity_identity.handle()?)?;

            // Skip dead/invalid players
            if pawn_info.player_health <= 0 || pawn_info.player_name.is_none() {
                continue;
            }

            // Team check
            if settings.autoaim_team_check && pawn_info.team_id == local_team {
                continue;
            }

            // Get head bone position
            let pawn_model = ctx
                .states
                .resolve::<StatePawnModelInfo>(entity_identity.handle()?)?;
            let cs2_model = ctx.states.resolve::<CS2Model>(pawn_model.model_address)?;

            let head_bone_index = match cs2_model
                .bones
                .iter()
                .position(|bone| bone.name == "head_0")
            {
                Some(idx) => idx,
                None => continue,
            };

            let head_position = match pawn_model.bone_states.get(head_bone_index) {
                Some(state) => state.position,
                None => continue,
            };

            // Convert to screen coordinates
            let screen_pos = match view.world_to_screen(&head_position, true) {
                Some(pos) => pos,
                None => continue,
            };

            // Calculate distance to screen center
            let dx = screen_pos.x - screen_center[0];
            let dy = screen_pos.y - screen_center[1];
            let distance = (dx * dx + dy * dy).sqrt();

            if distance > settings.autoaim_max_distance {
                continue;
            }

            if distance < best_distance {
                best_distance = distance;
                best_target = Some(AimTarget {
                    screen_pos: [screen_pos.x, screen_pos.y],
                    player_name: pawn_info.player_name.clone(),
                });
            }
        }

        Ok(best_target)
    }
}

#[derive(Clone)]
struct AimTarget {
    screen_pos: [f32; 2],
    player_name: Option<String>,
}

impl Enhancement for AutoAim {
    fn update(&mut self, ctx: &crate::UpdateContext) -> anyhow::Result<()> {
        let settings = ctx.states.resolve::<AppSettings>(())?;

        if !settings.autoaim_enabled {
            return Ok(());
        }

        if self.last_aim_time.elapsed() < std::time::Duration::from_millis(40) {
            return Ok(());
        }

        // Find best target
        let target = match self.find_best_target(ctx, &settings)? {
            Some(t) => t,
            None => return Ok(()),
        };

        let view = ctx.states.resolve::<ViewController>(())?;

        let screen_center = [
            view.screen_bounds.x / 2.0,
            view.screen_bounds.y / 2.0,
        ];

        let request = TrajectoryRequest {
            start: MousePoint {
                x: f64::from(screen_center[0]),
                y: f64::from(screen_center[1]),
            },
            end: MousePoint {
                x: f64::from(target.screen_pos[0]),
                y: f64::from(target.screen_pos[1]),
            },
            num_points: Some(48),
            jitter_amplitude: Some(0.3),
            speed_factor: Some(1.0),
            seed: None,
        };

        let response = match self.mouse_controller() {
            Some(controller) => controller
                .generate_trajectory(&request)
                .context("human mouse trajectory generation")?,
            None => return Ok(()),
        };

        let mut previous_point = request.start.clone();
        let mut states = Vec::with_capacity(response.points.len());
        for point in response.points {
            let delta_x = (point.x - previous_point.x).round() as i32;
            let delta_y = (point.y - previous_point.y).round() as i32;
            states.push(MouseState {
                last_x: delta_x,
                last_y: delta_y,
                ..Default::default()
            });
            previous_point = point;
        }

        if !states.is_empty() {
            ctx.cs2.send_mouse_state(&states)?;
        }

        self.last_aim_time = std::time::Instant::now();

        log::debug!(
            "AutoAim: targeting {} at screen pos ({:.0}, {:.0}) via HumanMoveMouse",
            target
                .player_name
                .as_ref()
                .unwrap_or(&"Unknown".to_string()),
            target.screen_pos[0],
            target.screen_pos[1]
        );

        Ok(())
    }

    fn render(
        &self,
        _states: &utils_state::StateRegistry,
        _ui: &imgui::Ui,
        _unicode_text: &UnicodeTextRenderer,
    ) -> anyhow::Result<()> {
        Ok(())
    }
}
