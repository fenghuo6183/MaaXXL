//! A separate local reader. It never enters the daily queue or constructs an ADB client.
use super::*;
use maa_xxl::pet::replay;

impl App {
    pub(super) unsafe fn replay_pet(&self) -> Result<(), String> {
        let Some(path) = self.choose_file(
            w!("培欲回放清单 (*.json)\0*.json\0\0"),
            w!("打开本机回放清单，然后选择角色"),
        ) else {
            return Ok(());
        };
        let dir = path.parent().ok_or("未找到清单目录")?.to_owned();
        let mut plan = replay::load_plan(&path)?;
        let roles = replay::roles(&dir)?;
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return Err("无法打开角色菜单".into());
        }
        for (index, (id, name)) in roles.iter().enumerate() {
            let label = wide(&format!("{}  {id}", name.replace('&', "&&")));
            let column = if index > 0 && index % 18 == 0 {
                MF_MENUBARBREAK
            } else {
                0
            };
            if AppendMenuW(menu, MF_STRING | column, index + 1, label.as_ptr()) == 0 {
                DestroyMenu(menu);
                return Err("角色列表加载失败".into());
            }
        }
        let mut rect = mem::zeroed::<RECT>();
        GetWindowRect(self.control(PET_REPLAY), &mut rect);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            rect.left,
            rect.bottom,
            0,
            self.hwnd,
            ptr::null(),
        );
        DestroyMenu(menu);
        if choice <= 0 {
            return Ok(());
        }
        let Some((role, name)) = roles.get(choice as usize - 1) else {
            return Err("角色选择无效".into());
        };
        plan.role = *role;
        if self.pending.borrow().is_some() || self.shutdown.active() || self.updates.busy() {
            return Err("请等待当前任务结束".into());
        }
        let (send, receive) = mpsc::channel();
        if SetTimer(self.hwnd, TIMER, 40, None) == 0 {
            return Err("无法启动回放".into());
        }
        self.discard.set(false);
        self.pending.replace(Some(receive));
        self.enable_actions();
        self.append_log(&format!("正在离线回放 · {name} · 不会操作设备或消耗 PLAY"));
        if thread::Builder::new()
            .spawn(move || {
                let text = match replay::play(&dir, &plan) {
                    Ok(report) => report.summary(),
                    Err(reason) => format!("离线回放已停止，{reason}"),
                };
                let _ = send.send(Ok(Response::PetReplay(text)));
            })
            .is_err()
        {
            self.poll()
        }
        Ok(())
    }
}
