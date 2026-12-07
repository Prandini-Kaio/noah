use eframe::egui::{self, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use noah_workspace::measurement::{self, Anchor, LengthUnit};
use noah_workspace::{Geometry, Placement, Scene, session};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::Duration,
};
mod alignment;
mod animation;
mod blast;
mod browser;
mod cleaning;
mod effects;
mod jobs;
mod logs;
mod metrology;
mod preferences;
mod preparation;
mod reconstruction;
mod revisions;
mod shell;
mod theme;
mod viewport_tools;
use browser::{Browser, Purpose};
use noah_workspace::{camera::Projection, view::ThemeMode};
#[derive(Clone)]
enum Replace {
    New,
    Session(PathBuf),
    Demo(PathBuf),
    AlignmentKit([PathBuf; 2]),
    ArmourDemo(PathBuf),
}
struct Desktop {
    scene: Scene,
    revisions: revisions::RevisionsUi,
    preferences: preferences::Preferences,
    show_general: bool,
    pipeline_tab: usize,
    inspector_tab: usize,
    show_effects: bool,
    log_step: Option<usize>,
    log_stream: usize,
    focus_loaded: bool,
    edit_loaded: bool,
    preparation: preparation::PreparationUi,
    cleaning: cleaning::CleaningUi,
    alignment: alignment::AlignmentUi,
    message: String,
    error: bool,
    dirty: bool,
    pending: Option<Receiver<noah_workspace::Result<Scene>>>,
    pending_session: bool,
    shown: usize,
    browser: Option<Browser>,
    last_dir: PathBuf,
    replace: Option<Replace>,
    confirm_close: bool,
    allow_close: bool,
    reconstruction: jobs::ReconstructionJob,
    solidify_worker: Option<Receiver<noah_pipeline::Result<PathBuf>>>,
    show_reconstruction: bool,
    show_logs: bool,
    log_text: String,
    new_group_name: String,
    show_measurements: bool,
    measure_mode: bool,
    anchors: Vec<Anchor>,
    measure_name: String,
    known_distance: f64,
    length_unit: LengthUnit,
    scale_provenance: String,
    transition: Option<animation::ExplosionTransition>,
    show_visual: bool,
    hover_anchor: Option<Anchor>,
    hover_pixel: Option<[f64; 2]>,
    hover_updated: std::time::Instant,
    exact_a: usize,
    exact_b: usize,
    exact_c: usize,
    measurement_tool: metrology::MeasurementTool,
    bounds_cache: metrology::BoundsCache,
    blast: Option<blast::Blast>,
    blast_mode: bool,
    blast_selected: bool,
    blast_strength: f64,
    blast_detail: u32,
    panel_fragments: bool,
    blast_follow: bool,
    wire_overlay: bool,
    module: shell::Module,
    tool: shell::Tool,
    left_visible: bool,
    right_visible: bool,
    maximized: bool,
    tree_search: String,
    tree_matches: std::collections::HashSet<String>,
    analysis_tab: bool,
    display_mode: shell::DisplayMode,
    show_mesh: bool,
    show_clouds: bool,
}
impl Desktop {
    fn new(cc: &eframe::CreationContext<'_>, mut scene: Scene) -> Self {
        if scene.selected.is_none() && scene.items.len() == 1 {
            scene.selected = Some(scene.items[0].id.clone());
        }
        let initial_module = if scene.items.is_empty() {
            shell::Module::Reconstruction
        } else if scene.assemblies.is_empty() {
            shell::Module::Inspection
        } else {
            shell::Module::Assembly
        };
        theme::apply(&cc.egui_ctx, scene.view.theme);
        let display_mode = if scene.wireframe {
            shell::DisplayMode::Wire
        } else {
            shell::DisplayMode::Solid
        };
        let (preferences, pref_error) = preferences::Preferences::load();
        let reconstruction = jobs::ReconstructionJob::configured(
            preferences.engine.clone(),
            preferences.images.clone(),
            preferences.output.clone(),
        );
        let preparation = preparation::PreparationUi::with_parent(
            preferences.directory(Purpose::PreparationOutput),
        );
        let cleaning =
            cleaning::CleaningUi::with_parent(preferences.directory(Purpose::CleaningOutput));
        Self {
            preferences,
            show_general: false,
            pipeline_tab: 0,
            inspector_tab: 0,
            show_effects: false,
            log_step: None,
            log_stream: 0,
            focus_loaded: false,
            edit_loaded: false,
            scene,
            revisions: Default::default(),
            preparation,
            cleaning,
            alignment: Default::default(),
            message: pref_error
                .clone()
                .unwrap_or_else(|| "Pronto · importe fotos ou abra um objeto para começar.".into()),
            error: pref_error.is_some(),
            dirty: false,
            pending: None,
            pending_session: false,
            shown: 0,
            browser: None,
            last_dir: std::env::current_dir().unwrap_or_default(),
            replace: None,
            confirm_close: false,
            allow_close: false,
            reconstruction,
            solidify_worker: None,
            show_reconstruction: false,
            show_logs: false,
            log_text: String::new(),
            new_group_name: "Nova montagem".into(),
            show_measurements: false,
            measure_mode: false,
            anchors: vec![],
            measure_name: "Distância 1".into(),
            known_distance: 100.,
            length_unit: LengthUnit::Millimetre,
            scale_provenance: "Referência informada pelo usuário".into(),
            transition: None,
            show_visual: false,
            hover_anchor: None,
            hover_pixel: None,
            hover_updated: std::time::Instant::now(),
            exact_a: 1,
            exact_b: 2,
            exact_c: 3,
            measurement_tool: metrology::MeasurementTool::Distance,
            bounds_cache: Default::default(),
            blast: None,
            blast_mode: false,
            blast_selected: false,
            blast_strength: 1.4,
            blast_detail: 3,
            panel_fragments: false,
            blast_follow: true,
            wire_overlay: false,
            module: initial_module,
            tool: shell::Tool::Orbit,
            left_visible: true,
            right_visible: true,
            maximized: false,
            tree_search: String::new(),
            tree_matches: Default::default(),
            analysis_tab: false,
            display_mode,
            show_mesh: true,
            show_clouds: true,
        }
    }
    fn notice(&mut self, result: noah_workspace::Result<()>, success: &str) {
        match result {
            Ok(()) => {
                self.message = success.into();
                self.error = false;
            }
            Err(error) => {
                self.message = error.to_string();
                self.error = true;
            }
        }
    }
    fn choose(&mut self, purpose: Purpose) {
        let mut browser = Browser::new(purpose, &self.preferences.directory(purpose));
        if matches!(purpose, Purpose::Export) {
            let mesh = self
                .scene
                .items
                .iter()
                .find(|i| Some(&i.id) == self.scene.selected.as_ref())
                .is_some_and(|i| matches!(i.geometry.as_ref(), Geometry::Mesh(_)));
            browser.export_extension(mesh);
        }
        self.browser = Some(browser);
    }
    fn load_source(&mut self, path: PathBuf) {
        self.load_source_mode(path, false);
    }
    fn load_sparse_source(&mut self, path: PathBuf) {
        self.load_source_mode(path, true);
    }
    fn load_source_mode(&mut self, path: PathBuf, sparse: bool) {
        self.end_comparison();
        self.restore_blast();
        let (tx, rx) = mpsc::channel();
        let mut scene = self.scene.clone();
        std::thread::spawn(move || {
            let result = (if sparse {
                scene.add_sparse_source(&path)
            } else {
                scene.add_source(&path)
            })
            .map(|()| {
                scene.selected = scene.items.last().map(|i| i.id.clone());
                scene
            });
            let _ = tx.send(result);
        });
        self.pending = Some(rx);
        self.pending_session = false;
        self.message = "Abrindo e verificando a origem...".into();
        self.error = false;
    }
    fn replace_scene(&mut self, action: Replace) {
        self.end_comparison();
        if matches!(action, Replace::New) {
            self.blast = None;
            self.alignment = Default::default();
            self.display_mode = shell::DisplayMode::Solid;
            self.wire_overlay = false;
            self.scene = Scene::default();
            self.cleaning = cleaning::CleaningUi::with_parent(
                self.preferences.directory(Purpose::CleaningOutput),
            );
            self.anchors.clear();
            self.measure_mode = false;
            self.transition = None;
            self.dirty = false;
            self.message = "Novo workspace. Importe componentes para começar.".into();
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending_session = matches!(action, Replace::Session(_));
        std::thread::spawn(move || {
            let result = match action {
                Replace::Session(p) => session::load(&p),
                Replace::ArmourDemo(p) => noah_workspace::demo::create_armour(&p),
                Replace::Demo(p) => noah_workspace::demo::create(&p),
                Replace::AlignmentKit(paths) => (|| {
                    let mut scene = Scene::default();
                    for path in paths {
                        scene.add_source(&path)?;
                    }
                    scene.selected = scene.items.last().map(|i| i.id.clone());
                    Ok(scene)
                })(),
                Replace::New => Ok(Scene::default()),
            };
            let _ = tx.send(result);
        });
        self.pending = Some(rx);
        self.message = "Preparando workspace...".into();
        self.error = false;
    }
    fn request_replace(&mut self, action: Replace) {
        if self.dirty || self.cleaning_target().is_some() {
            self.replace = Some(action);
        } else {
            self.replace_scene(action);
        }
    }
    fn browser_result(&mut self, purpose: Purpose, path: PathBuf) {
        self.last_dir = if path.is_dir() {
            path.clone()
        } else {
            path.parent().unwrap_or(Path::new(".")).to_path_buf()
        };
        let dir = if path.is_dir() {
            path.clone()
        } else {
            path.parent().unwrap_or(Path::new(".")).to_path_buf()
        };
        self.preferences.remember(purpose, &dir);
        match purpose {
            Purpose::AdditionalImages => {
                self.reconstruction.additional_images = path;
                self.notice(
                    Ok(()),
                    "Fotos adicionais selecionadas; a revisão preservará o pai.",
                );
            }
            Purpose::CompareReference => self.revisions.reference = path,
            Purpose::CompareUpdated => self.revisions.updated = path,
            Purpose::ComparisonOpen => self.reopen_comparison(path),
            Purpose::ComparisonReport => {
                let result = self
                    .revisions
                    .comparison
                    .as_ref()
                    .ok_or_else(|| "calcule a comparação primeiro".into())
                    .and_then(|c| noah_photogrammetry::comparison::save(c, &path));
                self.notice(
                    result,
                    "Comparação salva com hashes e referencial explícito.",
                );
            }
            Purpose::Import | Purpose::Project => self.load_source(path),
            Purpose::OpenSession => self.request_replace(Replace::Session(path)),
            Purpose::SaveSession => {
                let result = session::save(&self.scene, &path);
                if result.is_ok() {
                    self.dirty = false;
                }
                self.notice(result, "Workspace salvo. Fontes e montagem preservadas.");
            }
            Purpose::Demo => self.request_replace(Replace::Demo(path)),
            Purpose::ArmourDemo => self.request_replace(Replace::ArmourDemo(path)),
            Purpose::PreparationOutput => {
                self.preparation.parent = path;
                self.notice(
                    Ok(()),
                    "Pasta do preparo atualizada. As outras pastas foram mantidas.",
                );
            }
            Purpose::CleaningOutput => {
                self.cleaning.parent = path;
                self.notice(Ok(()), "Pasta das revisões de nuvem atualizada.");
            }
            Purpose::Images => {
                self.show_reconstruction = true;
                self.pipeline_tab = 0;
                self.preferences.images = path.clone();
                self.reconstruction.images = path;
                self.reconstruction.source_run = None;
                self.reconstruction.refine_parent = None;
                self.reconstruction.clean_revision = None;
                self.notice(
                    Ok(()),
                    "Fotografias selecionadas. Confira a configuração no passo 1.",
                );
            }
            Purpose::Engine => {
                self.preferences.engine = path.clone();
                self.reconstruction.engine = path;
                self.notice(
                    Ok(()),
                    "Executável COLMAP selecionado e lembrado para as próximas sessões.",
                );
            }
            Purpose::Output => {
                self.preferences.output = path.clone();
                self.reconstruction.parent = path;
                self.notice(
                    Ok(()),
                    "Destino da pipeline atualizado. Preparo e limpeza mantêm pastas próprias.",
                );
            }
            Purpose::ExportMeasurements => {
                let result = measurement::export_report(&self.scene, &path);
                self.notice(result, "Relatório de medições exportado.");
            }
            Purpose::Export => {
                let result = self
                    .scene
                    .items
                    .iter()
                    .position(|i| Some(&i.id) == self.scene.selected.as_ref())
                    .ok_or_else(|| "Selecione uma peça, não uma montagem".into())
                    .and_then(|i| noah_workspace::export_item(&self.scene, i, &path));
                self.notice(
                    result,
                    "Peça montada e metadados exportados; explosão não aplicada.",
                );
            }
        }
        self.save_preferences();
    }
    fn tree(&mut self, ui: &mut egui::Ui, parent: Option<&str>, depth: usize) {
        if depth > 64 {
            return;
        }
        let groups: Vec<_> = self
            .scene
            .assemblies
            .iter()
            .filter(|g| g.parent.as_deref() == parent && self.tree_matches.contains(&g.id))
            .map(|g| (g.id.clone(), g.name.clone()))
            .collect();
        for (id, name) in groups {
            let response = egui::CollapsingHeader::new(format!(
                "M  {}",
                name.chars().take(24).collect::<String>()
            ))
            .id_salt(&id)
            .default_open(true)
            .show(ui, |ui| self.tree(ui, Some(&id), depth + 1));
            if response.header_response.clicked() {
                self.scene.selected = Some(id);
                self.dirty = true;
            }
        }
        for item in &mut self.scene.items {
            if item.parent.as_deref() != parent || !self.tree_matches.contains(&item.id) {
                continue;
            }
            ui.horizontal(|ui| {
                if ui.checkbox(&mut item.visible, "").changed() {
                    self.dirty = true;
                }
                let kind = if matches!(item.geometry.as_ref(), Geometry::Mesh(_)) {
                    "Malha"
                } else {
                    "Nuvem"
                };
                if ui
                    .selectable_label(
                        self.scene.selected.as_ref() == Some(&item.id),
                        format!("{kind}  {}", item.name),
                    )
                    .clicked()
                {
                    self.scene.selected = Some(item.id.clone());
                    self.dirty = true;
                }
            });
        }
    }
    fn viewport(&mut self, ctx: &egui::Context) {
        let palette = self.palette();
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(palette.viewport)).show(ctx,|ui|{
            let (response,painter)=ui.allocate_painter(ui.available_size(),Sense::click_and_drag());let outer=response.rect;let rect=if self.scene.view.rulers{Rect::from_min_max(outer.min+Vec2::splat(viewport_tools::RULER),outer.max)}else{outer};let size=[rect.width() as f64,rect.height() as f64];
            if response.dragged() && self.pending.is_none() && !self.cleaning.rect_mode{self.stop_transition();let delta=ctx.input(|i|i.pointer.delta());let pan=self.tool==shell::Tool::Pan||response.dragged_by(egui::PointerButton::Secondary)||response.dragged_by(egui::PointerButton::Middle)||ctx.input(|i|i.modifiers.shift);if pan{self.scene.camera.pan([delta.x as f64,delta.y as f64],size[1]);}else if self.tool==shell::Tool::Orbit{self.scene.camera.orbit([delta.x as f64,delta.y as f64]);}self.dirty=true;}
            if response.hovered() && self.pending.is_none(){let scroll=ctx.input(|i|i.smooth_scroll_delta.y);if scroll!=0.{self.stop_transition();self.scene.camera.zoom(scroll as f64);self.dirty=true;}}
            if !ctx.wants_keyboard_input()&&ctx.input(|i|i.key_pressed(egui::Key::F)){self.fit_view();}
            let aligning=self.alignment.preview && self.alignment.plan.as_ref().is_some_and(|p|p.is_current(&self.scene));
            let comparing=self.revisions.preview.is_some();
            let mut display_scene=self.revisions.preview.clone().unwrap_or_else(||self.scene.clone());
            if comparing{display_scene.camera=self.scene.camera.clone();}
            if aligning && let Some(plan)=&self.alignment.plan && let Some(item)=display_scene.items.iter_mut().find(|i|i.id==plan.source().item_id){item.placement=plan.placement().clone();display_scene.explosion=0.;}
            if let Some(t)=&self.transition{display_scene.explosion=t.value();display_scene.camera=t.camera();}
            if let Some(b)=&self.blast&&let Some(c)=b.camera(){display_scene.camera=c;}
            let display_painter=painter.with_clip_rect(rect);
            let to_screen=|p:[f64;2]|Pos2::new(rect.left()+p[0] as f32,rect.top()+p[1] as f32);
            if self.scene.grid&&display_scene.camera.projection==Projection::Orthographic{viewport_tools::ortho_grid(&display_painter,&display_scene,rect,palette);}
            if self.scene.grid&&display_scene.camera.projection==Projection::Perspective{
                let center=self.scene.camera.target;let step=10f64.powf((self.scene.camera.distance/8.).log10().floor());let range=10;
                for i in -range..=range{for axis in 0..2{let mut a=center;let mut b=center;a[2]=0.;b[2]=0.;a[axis]+=i as f64*step;b[axis]+=i as f64*step;a[1-axis]-=range as f64*step;b[1-axis]+=range as f64*step;
                    if let (Some(a),Some(b))=(display_scene.camera.project(a,size),display_scene.camera.project(b,size)){display_painter.line_segment([to_screen([a[0],a[1]]),to_screen([b[0],b[1]])],Stroke::new(1.0_f32,palette.border.gamma_multiply(0.55)));}
                }}
            }
            for item in &mut display_scene.items { if matches!(item.geometry.as_ref(),Geometry::Mesh(_)) && !self.show_mesh || matches!(item.geometry.as_ref(),Geometry::Points(_)) && !self.show_clouds && !comparing {item.visible=false;} }
            display_scene.wireframe=self.display_mode==shell::DisplayMode::Wire || self.scene.wireframe;
            let mut primitives=noah_workspace::project(&display_scene,size);
            if self.display_mode==shell::DisplayMode::Points { primitives.retain(|p|p.pixels.len()==1); let transforms=display_scene.world_transforms(true).ok(); if let Some(ts)=transforms { let total:usize=display_scene.items.iter().filter(|i|i.visible && matches!(i.geometry.as_ref(),Geometry::Mesh(_))).map(|i|i.geometry.positions().len()).sum();let stride=total.div_ceil(noah_workspace::DISPLAY_POINTS).max(1);let mut serial=0;for (index,item) in display_scene.items.iter().enumerate().filter(|(_,i)|i.visible && matches!(i.geometry.as_ref(),Geometry::Mesh(_))) {for &p in item.geometry.positions(){let take=serial%stride==0;serial+=1;if take && let Ok(p)=ts[index].apply(p) && let Some(p)=display_scene.camera.project(p,size){primitives.push(noah_workspace::Primitive{item:index,pixels:vec![[p[0],p[1]]],depth:p[2],color:[142,187,210]});}}} } }
            if let Some(blast)=&self.blast {primitives.retain(|p|!blast.targets.contains(&p.item)); primitives.extend(blast.project(&display_scene.camera,size).into_iter().filter(|p|display_scene.items[p.item].visible));}
            if let Some(id)=self.cleaning_target(){primitives.retain(|p|display_scene.items[p.item].id!=id);}
            primitives.sort_by(|a,b|b.depth.total_cmp(&a.depth));self.shown=primitives.len()+self.cleaning_display_count();
            if response.clicked() && !comparing && !self.cleaning.rect_mode && self.pending.is_none()&& let Some(pos)=response.interact_pointer_pos() && rect.contains(pos){
                let point=[(pos.x-rect.left()) as f64,(pos.y-rect.top()) as f64];
                if aligning{self.notice(Err("Encerre a prévia de alinhamento para selecionar ou medir".into()),"");}
                else if self.blast.is_some(){self.notice(Err("Restaure o objeto antes de selecionar ou medir; os estilhaços são apenas visuais".into()),"");}
                else if self.measure_mode && self.transition.is_some(){self.notice(Err("Aguarde o fim da animação para selecionar vértices".into()),"");}
                else if self.measure_mode{
                    if let Some(anchor)=measurement::pick_anchor_controlled(&display_scene,point,size){
                        if self.anchors.contains(&anchor){self.notice(Err("Escolha um vértice distinto dos anteriores".into()),"");}
                        else{self.anchors.push(anchor);if self.anchors.len()==self.measurement_tool.points(){self.measure_mode=false;self.show_measurements=true;self.notice(Ok(()),"Vértices selecionados. Confira a medida antes de registrar.");}else{self.notice(Ok(()),&format!("Ponto escolhido; selecione {}.",["A","B","C"][self.anchors.len().min(2)]));}}
                    }else{let faces:usize=self.scene.items.iter().filter(|i|i.visible).map(|i|match i.geometry.as_ref(){Geometry::Mesh(m)=>m.triangles().len(),_=>0}).sum();let text=if self.scene.view.occlusion&&faces>200_000{"Proteção frontal limitada a 200 mil faces visíveis. Isole peças ou desative essa opção em Visual."}else if self.scene.view.selected_only&&self.scene.selected.is_none(){"Selecione uma peça/montagem ou desative o filtro em Visual."}else{"Nenhum vértice próximo. Aproxime a câmera e tente novamente."};self.notice(Err(text.into()),"");}
                }else{self.scene.selected=noah_workspace::pick(&primitives,point,7.).map(|i|self.scene.items[i].id.clone());self.dirty=true;}
            }
            let (fill_faces,draw_edges)=self.display_mode.mesh_style(self.scene.wireframe,self.wire_overlay);
            let mut mesh=egui::Mesh::default();let mut edges=Vec::new();
            for primitive in &primitives{
                if primitive.pixels.iter().flatten().any(|v|v.abs()>1e7){continue;}
                let selected=!comparing && (Some(&self.scene.items[primitive.item].id)==self.scene.selected.as_ref()||self.scene.selected.as_ref().is_some_and(|id|self.scene.belongs_to(primitive.item,id)));
                let original=primitive.color;let color=if selected{Color32::from_rgb(((original[0] as u16+palette.primary.r() as u16)/2) as u8,((original[1] as u16+palette.primary.g() as u16)/2) as u8,((original[2] as u16+palette.primary.b() as u16)/2) as u8)}else{Color32::from_rgb(original[0],original[1],original[2])};
                if primitive.pixels.len()==1{let pos=to_screen(primitive.pixels[0]);mesh.add_colored_rect(Rect::from_center_size(pos,Vec2::splat(self.scene.point_size)),color);}else{
                    let points:Vec<_>=primitive.pixels.iter().map(|&p|to_screen(p)).collect();
                    if fill_faces{let start=mesh.vertices.len() as u32;for &p in &points{mesh.colored_vertex(p,color);}mesh.indices.extend([start,start+1,start+2]);}
                    let line=if selected{palette.primary}else{palette.border};
                    if draw_edges {for i in 0..3{edges.push(egui::Shape::line_segment([points[i],points[(i+1)%3]],Stroke::new(1.0_f32,line)));}}
                }
            }
            display_painter.add(egui::Shape::mesh(mesh));display_painter.extend(edges);
            let visual_transforms=display_scene.world_transforms(true).ok();
            let anchor_screen=|a:&Anchor|self.scene.items.iter().position(|i|i.id==a.item_id).filter(|&index|self.scene.items[index].visible).and_then(|index|self.scene.items[index].geometry.positions().get(a.vertex).and_then(|&p|visual_transforms.as_ref().and_then(|ts|ts[index].apply(p).ok()))).and_then(|p|display_scene.camera.project(p,size)).map(|p|to_screen([p[0],p[1]]));
            for measure in self.scene.measurements.iter().filter(|_|!comparing && self.scene.view.annotations && self.blast.is_none() && !aligning){
                if let (Some(a),Some(b))=(anchor_screen(&measure.a),anchor_screen(&measure.b)){
                    display_painter.line_segment([a,b],Stroke::new(1.5_f32,palette.primary));display_painter.circle_filled(a,3.5,palette.primary);display_painter.circle_filled(b,3.5,palette.primary);
                    let label=match self.scene.distance(&measure.a,&measure.b){Ok(d)=>format!("{}: {:.*} {} (montado)",measure.name,self.scene.view.decimals,d.value,d.unit.map(|u|u.symbol()).unwrap_or("u. cena")),Err(_)=>format!("{}: recalibrar escala",measure.name)};
                    display_painter.text(a+(b-a)*0.5,egui::Align2::CENTER_BOTTOM,label,FontId::proportional(11.),palette.primary);
                }
            }
            for (i,a) in self.anchors.iter().filter(|_|self.blast.is_none()&&!comparing).enumerate(){if let Some(p)=anchor_screen(a){display_painter.circle_filled(p,6.,palette.warning);display_painter.text(p+Vec2::new(10.,-10.),egui::Align2::LEFT_BOTTOM,["A","B","C"].get(i).copied().unwrap_or("?"),FontId::proportional(14.),Color32::WHITE);}}
            if self.measure_mode{display_painter.text(rect.center_top()+Vec2::new(0.,25.),egui::Align2::CENTER_TOP,if self.measurement_tool==metrology::MeasurementTool::Angle{"ÂNGULO: clique A, B (vértice), C"}else{"DISTÂNCIA: clique A e B"},FontId::proportional(14.),palette.primary);}
            if self.measure_mode&&self.transition.is_none()&&self.blast.is_none(){ctx.request_repaint_after(Duration::from_millis(75));
                if let Some(pos)=response.hover_pos().filter(|pos|rect.contains(*pos)){
                    let pixel=[(pos.x-rect.left()) as f64,(pos.y-rect.top()) as f64];
                    if self.hover_pixel!=Some(pixel)&&self.hover_updated.elapsed()>Duration::from_millis(75){self.hover_anchor=measurement::pick_anchor_controlled(&display_scene,pixel,size);self.hover_pixel=Some(pixel);self.hover_updated=std::time::Instant::now();}
                    if let Some(a)=&self.hover_anchor&&let Some(p)=anchor_screen(a){display_painter.circle_stroke(p,9.,Stroke::new(1.5_f32,palette.primary));display_painter.line_segment([p-Vec2::new(13.,0.),p+Vec2::new(13.,0.)],Stroke::new(1.0_f32,palette.primary));display_painter.text(p+Vec2::new(15.,-15.),egui::Align2::LEFT_BOTTOM,format!("Vértice {}",a.vertex+1),FontId::proportional(11.),palette.primary);}
                }else{self.hover_anchor=None;self.hover_pixel=None;}
            }
            if !comparing && self.scene.view.annotations && self.blast.is_none() && !aligning{self.draw_inspection(&display_scene,&display_painter,rect);}
            if aligning{display_painter.text(rect.center_top()+Vec2::new(0.,60.),egui::Align2::CENTER_TOP,"PRÉVIA DE ALINHAMENTO · aplique ou cancele na janela",FontId::proportional(13.),palette.warning);}
            if !comparing{self.cleaning_viewport(ctx,&response,&display_painter,rect,&display_scene);}
            if comparing{display_painter.text(rect.center_top()+Vec2::new(0.,18.),egui::Align2::CENTER_TOP,"COMPARAÇÃO E6 · câmeras alinhadas · sem unidade física",FontId::proportional(13.),palette.warning);}
            viewport_tools::draw(&painter,&display_scene,outer,rect,palette,response.hover_pos());
            let top=rect.left_top()+Vec2::new(22.,22.);display_painter.text(top,egui::Align2::LEFT_TOP,if display_scene.camera.projection==Projection::Orthographic{"ORTOGRÁFICA · U/V"}else{"PERSPECTIVA"},FontId::proportional(11.),palette.secondary);
            display_painter.text(top+Vec2::new(0.,20.),egui::Align2::LEFT_TOP,format!("{} primitivas na tela",self.shown),FontId::proportional(10.),palette.secondary);
            if self.scene.items.is_empty()&&!comparing{let center=rect.center();display_painter.text(center-Vec2::new(0.,25.),egui::Align2::CENTER_CENTER,"Seu espaço de geometria",FontId::proportional(27.),palette.text);display_painter.text(center+Vec2::new(0.,20.),egui::Align2::CENTER_CENTER,"Importe fotos, uma geometria ou abra seu projeto.",FontId::proportional(13.),palette.secondary);
                let area=Rect::from_center_size(center+Vec2::new(0.,90.),Vec2::new(350.,85.));
                ui.scope_builder(egui::UiBuilder::new().max_rect(area),|ui|{ui.vertical_centered(|ui|{if theme::action(ui,"Importar fotos",palette,true).clicked(){self.choose(Purpose::Images);self.module=shell::Module::Reconstruction;self.show_reconstruction=true;self.pipeline_tab=0;self.right_visible=true;}ui.horizontal(|ui|{if ui.button("Abrir geometria").clicked(){self.choose(Purpose::Import);}
if ui.button("Abrir workspace").clicked(){self.choose(Purpose::OpenSession);}});});});
            }
            display_painter.text(rect.left_bottom()+Vec2::new(22.,-24.),egui::Align2::LEFT_BOTTOM,"Arrastar: órbita   •   Direito / Shift: pan   •   Roda: zoom   •   Clique: selecionar",FontId::proportional(10.),palette.secondary);
            display_painter.text(rect.right_bottom()-Vec2::new(20.,24.),egui::Align2::RIGHT_BOTTOM,"XYZ do arquivo",FontId::proportional(10.),palette.primary);
        });
    }
}
impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let solidification_poll = self.solidify_worker.as_ref().map(|rx| rx.try_recv());
        match solidification_poll {
            Some(Ok(Ok(output))) => {
                self.solidify_worker = None;
                self.message = format!("Sólido criado em {}. Abrindo resultado.", output.display());
                self.error = false;
                self.load_source(output.join("solid.obj"));
            }
            Some(Ok(Err(error))) => {
                self.solidify_worker = None;
                self.message = error.to_string();
                self.error = true;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.solidify_worker = None;
                self.message = "Processo de solidificação interrompido.".into();
                self.error = true;
            }
            Some(Err(mpsc::TryRecvError::Empty)) => {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            None => {}
        }
        let palette = self.palette();
        theme::apply(ctx, self.scene.view.theme);
        if self.scene.view.reduced_motion && self.transition.is_some() {
            self.transition = None;
            self.notice(Ok(()), "Vista aplicada sem animação (movimento reduzido).");
        }
        if let Some(t) = &mut self.transition {
            if t.tick(ctx.input(|i| i.stable_dt) as f64) {
                ctx.request_repaint_after(Duration::from_millis(16));
            } else {
                let exploded = t.to > 0.;
                self.transition = None;
                self.notice(
                    Ok(()),
                    if exploded {
                        "Vista explodida aplicada; geometria original preservada."
                    } else {
                        "Conjunto remontado."
                    },
                );
            }
        }
        let was_running = self.reconstruction.worker.is_some();
        self.reconstruction.refresh();
        if was_running && self.reconstruction.worker.is_none() {
            self.pipeline_tab = 2;
        }
        if self.reconstruction.worker.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    match result {
                        Ok(scene) => {
                            self.blast = None;
                            self.display_mode = if scene.wireframe {
                                shell::DisplayMode::Wire
                            } else {
                                shell::DisplayMode::Solid
                            };
                            self.alignment = Default::default();
                            self.cleaning = cleaning::CleaningUi::with_parent(
                                self.preferences.directory(Purpose::CleaningOutput),
                            );
                            self.scene = scene;
                            let focus = self.focus_loaded;
                            let edit = self.edit_loaded;
                            self.focus_loaded = false;
                            self.edit_loaded = false;
                            ctx.request_repaint();
                            self.transition = None;
                            self.hover_anchor = None;
                            self.anchors.clear();
                            self.measure_mode = false;
                            self.dirty = !self.pending_session;
                            self.notice(Ok(()), "Workspace aberto e verificado.");
                            if focus {
                                self.focus_result(edit);
                            }
                        }
                        Err(e) => {
                            self.focus_loaded = false;
                            self.edit_loaded = false;
                            self.notice(Err(e), "");
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.notice(
                        Err("Abertura interrompida; cena anterior preservada".into()),
                        "",
                    );
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50))
                }
            }
        }
        if let Some(blast) = &mut self.blast {
            if self.scene.view.reduced_motion && blast.playing {
                blast.progress = if blast.reverse { 0. } else { 1. };
                blast.playing = false;
            } else {
                blast.tick(ctx.input(|i| i.stable_dt) as f64);
            }
            if blast.playing {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
        }
        if self
            .blast
            .as_ref()
            .is_some_and(|b| b.reverse && b.progress == 0. && !b.playing)
        {
            self.restore_blast();
        }
        self.header(ctx);
        egui::TopBottomPanel::bottom("status")
            .exact_height(36.)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(10.);
                    if self.pending.is_some() {
                        ui.spinner();
                    }
                    ui.label(
                        RichText::new(if self.reconstruction.worker.is_some() {
                            "Processando · acompanhe em Reconstrução"
                        } else {
                            &self.message
                        })
                        .size(11.)
                        .color(if self.error {
                            palette.error
                        } else {
                            palette.secondary
                        }),
                    )
                    .on_hover_text(&self.message);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(10.);
                        ui.label(
                            RichText::new(if self.dirty {
                                "ALTERAÇÕES NÃO SALVAS"
                            } else {
                                "WORKSPACE LOCAL"
                            })
                            .size(10.)
                            .color(palette.primary),
                        );
                    });
                });
            });
        if !self.maximized && self.left_visible {
            self.left(ctx);
        }
        if !self.maximized && self.right_visible {
            self.inspector(ctx);
        }
        self.viewport_toolbar(ctx);
        self.viewport(ctx);
        if self.transition.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        if self.show_measurements {
            self.alignment.preview = false;
            self.restore_blast();
            self.measurement_window(ctx);
        }
        if self.alignment.open {
            self.alignment_window(ctx);
        }
        if self.show_visual {
            self.visual_window(ctx);
        }
        if self.show_reconstruction {
            self.reconstruction_window(ctx);
        }
        self.preparation_window(ctx);
        self.cleaning_window(ctx);
        self.revisions_window(ctx);
        self.general_window(ctx);
        if self.show_effects {
            self.effects_window(ctx);
        }
        if self.show_logs {
            self.logs_window(ctx);
        }
        let mut choice = None;
        if let Some(browser) = &mut self.browser {
            let purpose = browser.purpose;
            if let Some(path) = browser.show(ctx) {
                choice = Some((purpose, path));
            }
            if browser.closed {
                self.preferences
                    .remember(browser.purpose, browser.directory());
                self.browser = None;
                self.save_preferences();
            }
        }
        if let Some((purpose, path)) = choice {
            self.browser_result(purpose, path);
        }
        if let Some(action) = self.replace.clone() {
            egui::Window::new("Substituir workspace?")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label("Existem ajustes não salvos. Salve uma revisão antes de continuar.");
                    ui.horizontal(|ui| {
                        if ui.button("Continuar editando").clicked() {
                            self.replace = None;
                        }
                        if ui.button("Descartar e continuar").clicked() {
                            self.replace = None;
                            self.replace_scene(action);
                        }
                    });
                });
        }
        if ctx.input(|i| i.viewport().close_requested())
            && (self.dirty
                || self.cleaning_target().is_some()
                || self.reconstruction.worker.is_some())
            && !self.allow_close
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_close = true;
        }
        if self.confirm_close {
            egui::Window::new("Antes de sair")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    let busy = self.reconstruction.worker.is_some();
                    ui.label(if busy {
                        "Há uma reconstrução em andamento. Cancele e aguarde o encerramento."
                    } else {
                        "Existem ajustes não salvos. Salve uma revisão para preservá-los."
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Continuar no workspace").clicked() {
                            self.confirm_close = false;
                        }
                        if busy {
                            if ui.button("Cancelar reconstrução").clicked() {
                                let r = self.reconstruction.cancel();
                                self.notice(r, "Cancelamento solicitado.");
                            }
                        } else if ui.button("Sair sem salvar").clicked() {
                            self.allow_close = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                });
        }
    }
}
fn main() -> eframe::Result {
    if std::env::args().any(|a| a == "--help") {
        println!(
            "NOAH 2.0 — Workspace e montagens\nInicie sem argumentos para operar pela interface.\nOpcional: noah-desktop [fonte ... | workspace.json]"
        );
        return Ok(());
    }
    let mut scene = Scene::default();
    for path in std::env::args().skip(1) {
        let path = PathBuf::from(path);
        let result = if path.extension().is_some_and(|e| e == "json") {
            session::load(&path).map(|loaded| scene = loaded)
        } else {
            scene.add_source(&path)
        };
        if let Err(error) = result {
            eprintln!("NOAH: {error}");
            std::process::exit(1);
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1420., 900.])
            .with_min_inner_size([1180., 760.])
            .with_position([0., 0.]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "NOAH 2.0 — Workspace e montagens",
        options,
        Box::new(move |cc| Ok(Box::new(Desktop::new(cc, scene)))),
    )
}

impl Desktop {
    fn palette(&self) -> theme::Palette {
        theme::Palette::new(self.scene.view.theme)
    }
    fn stop_transition(&mut self) {
        if let Some(b) = &mut self.blast
            && let Some(c) = b.camera()
        {
            self.scene.camera = c;
            b.frame = None;
        }
        self.hover_anchor = None;
        self.hover_pixel = None;
        if let Some(t) = self.transition.take() {
            self.scene.explosion = t.value();
            self.scene.camera = t.camera();
        }
    }
    fn animate_explosion(&mut self, target: f64) {
        self.alignment.preview = false;
        self.blast = None;
        self.stop_transition();
        let from = self.scene.explosion;
        let camera_from = self.scene.camera.clone();
        self.scene.explosion = target;
        if let Err(e) = self
            .scene
            .validate_world()
            .and_then(|()| self.scene.fit(false))
        {
            self.scene.explosion = from;
            self.scene.camera = camera_from;
            self.notice(Err(e), "");
            return;
        }
        if !self.scene.view.reduced_motion && (from - target).abs() > 1e-9 {
            self.transition = Some(animation::ExplosionTransition {
                from,
                to: target,
                camera_from,
                camera_to: self.scene.camera.clone(),
                elapsed: 0.,
                duration: 0.9,
            });
        }
        self.hover_anchor = None;
        self.measure_mode = false;
        self.dirty = true;
        self.notice(
            Ok(()),
            if self.transition.is_some() {
                if target > 0. {
                    "Separando componentes · geometria original preservada"
                } else {
                    "Remontando o conjunto"
                }
            } else if target > 0. {
                "Vista explodida aplicada; geometria original preservada."
            } else {
                "Conjunto remontado."
            },
        );
    }
    fn preset(&mut self, view: &str) {
        self.stop_transition();
        self.scene.camera.projection = Projection::Orthographic;
        match view {
            "Frontal" => {
                self.scene.camera.yaw = -std::f64::consts::FRAC_PI_2;
                self.scene.camera.pitch = 0.;
            }
            "Superior" => {
                self.scene.camera.yaw = -std::f64::consts::FRAC_PI_2;
                self.scene.camera.pitch = std::f64::consts::FRAC_PI_2;
            }
            "Lateral" => {
                self.scene.camera.yaw = 0.;
                self.scene.camera.pitch = 0.;
            }
            _ => {
                self.scene.camera.yaw = -1.1;
                self.scene.camera.pitch = 0.45;
            }
        }
        let r = self.scene.fit(false);
        self.notice(r, "Vista ortográfica aplicada. Réguas uniformes na tela.");
        self.dirty = true;
    }
    fn visual_window(&mut self, ctx: &egui::Context) {
        let palette = self.palette();
        let was_wire = self.scene.wireframe;
        let mut open = self.show_visual;
        egui::Window::new("Visualização · Arctic").open(&mut open).default_width(390.).show(ctx,|ui|{
   ui.label(RichText::new("APARÊNCIA").size(11.).color(palette.secondary));
   ui.horizontal(|ui|{if ui.selectable_value(&mut self.scene.view.theme,ThemeMode::ArcticDark,"Arctic Dark").changed(){self.dirty=true;}
if ui.selectable_value(&mut self.scene.view.theme,ThemeMode::ArcticLight,"Arctic Light").changed(){self.dirty=true;}});
   ui.separator();ui.label("PROJEÇÃO");
   ui.horizontal(|ui|{if ui.selectable_value(&mut self.scene.camera.projection,Projection::Perspective,"Perspectiva").changed(){let projection=self.scene.camera.projection;self.stop_transition();self.scene.camera.projection=projection;self.dirty=true;}
if ui.selectable_value(&mut self.scene.camera.projection,Projection::Orthographic,"Ortográfica").changed(){let projection=self.scene.camera.projection;self.stop_transition();self.scene.camera.projection=projection;self.dirty=true;}});
   ui.horizontal(|ui|{for name in ["Frontal","Superior","Lateral"]{if ui.button(name).clicked(){self.preset(name);}}});
   ui.label(RichText::new("Ortográfica: escala uniforme. Perspectiva: régua referida ao plano do alvo, não a todas as profundidades.").size(11.).color(palette.secondary));
   ui.separator();
   for (value,label) in [(&mut self.scene.view.rulers,"Réguas e escala"),(&mut self.scene.view.axes,"Eixos de orientação"),(&mut self.scene.view.annotations,"Anotações de medida"),(&mut self.scene.grid,"Grade de navegação"),(&mut self.scene.wireframe,"Malha em arame (sem sólido)"),(&mut self.scene.view.reduced_motion,"Reduzir movimentos")]{if ui.checkbox(value,label).changed(){self.dirty=true;}}
   ui.label("E4 · SELEÇÃO DE VÉRTICES");if ui.add(egui::Slider::new(&mut self.scene.view.snap_radius,3.0..=24.0).text("Raio / px")).changed(){self.dirty=true;}
   if ui.checkbox(&mut self.scene.view.selected_only,"Somente peça/montagem selecionada").changed(){self.dirty=true;}
   if ui.checkbox(&mut self.scene.view.occlusion,"Evitar vértices atrás de faces").changed(){self.dirty=true;}
   if ui.add(egui::Slider::new(&mut self.scene.view.decimals,0..=9).text("Casas decimais")).changed(){self.dirty=true;}
   ui.label(RichText::new("Casas decimais alteram a exibição, não a exatidão física. Preferências acompanham o workspace.").size(10.).color(palette.secondary));
  });
        if self.scene.wireframe != was_wire {
            self.display_mode = if self.scene.wireframe {
                shell::DisplayMode::Wire
            } else {
                shell::DisplayMode::Solid
            };
        }
        self.show_visual = open;
    }
}

fn kit_path(relative: &str) -> Option<PathBuf> {
    let packaged = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.join("examples").join(relative)));
    packaged.filter(|p| p.exists()).or_else(|| {
        let p = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples")
            .join(relative);
        p.exists().then_some(p)
    })
}
