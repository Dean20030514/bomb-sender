//! 轰炸 v3.3 —— Windows 前台窗口自动发送器
//!
//! 原生单文件 exe：无运行时、无自解压、冷启动毫秒级；面板与命令行同一个程序。

mod batch;
mod cli;
mod config;
mod gui;
mod logx;
mod plan;
mod platform;
mod rate;
mod rng;
mod selfcheck;
mod sender;
mod template;
mod text;
#[cfg(test)]
mod tests;
mod timewin;
mod w32;

use clap::Parser;
use std::io::Write;

use cli::Cli;

pub const APP_NAME: &str = "轰炸";
pub const VERSION: &str = "3.4";

fn main() {
    let code = real_main();
    std::process::exit(code);
}

fn real_main() -> i32 {
    let cli = Cli::parse();

    if cli.self_test {
        return selfcheck::run();
    }

    // 双击（无参数）或 --gui：开面板。
    let gui_mode = cli.gui || std::env::args_os().len() == 1;
    if gui_mode {
        gui::hide_console();
    }

    // 单实例锁：面板与命令行共用一把。两份实例同时抢键盘，内容可能打进错误的窗口；
    // 面板双开还会让 usage.json 后写覆盖前写，跨运行计数丢失。
    let _lock = if cli.allow_multi {
        None
    } else {
        let inst = w32::single::SingleInstance::acquire("bomb_sender_v30");
        if !inst.acquired() {
            if gui_mode {
                // 已经在跑：把那个面板叫到前台；找不到再弹提示
                if !gui::focus_existing() {
                    gui::warn_already_running();
                }
            } else {
                println!("已经有一个实例在运行。同时跑两个会互相抢键盘，内容可能打到错误的窗口。");
                println!("确认要并行，加 --allow-multi。");
            }
            return 3;
        }
        Some(inst)
    };

    // 面板模式：控制台已在上面藏掉。
    if gui_mode {
        let mut cfg = config::load();
        // `--gui` 后面带的参数也生效（例如 --gui -c "草稿" -n 5 用来预填面板）
        if cli.gui {
            cli.apply(&mut cfg);
        }
        logx::init(&cfg, cli.verbose);
        return gui::run(cfg);
    }

    let mut cfg = config::load();
    cli.apply(&mut cfg);

    let log_path = logx::init(&cfg, cli.verbose);

    if let Err(msg) = cfg.validate() {
        println!("错误：{msg}");
        return 2;
    }

    let mut watcher = w32::AbortWatcher::new(&cfg.hotkey);

    if !cfg.dry_run && !timewin::wait_for_window(&cfg, &mut watcher) {
        return 0;
    }

    if !cfg.batch.is_empty() {
        return batch::run(cfg, &mut watcher, &log_path);
    }

    let pools = match text::load_pools(&cfg.pool) {
        Ok(p) => p,
        Err(e) => {
            println!("错误：{e}");
            return 2;
        }
    };
    let messages = text::build_messages(&cfg, cfg.count as usize, &pools, None, "");
    if messages.is_empty() {
        println!("错误：拆分后没有任何有效行。");
        return 2;
    }

    plan::print_plan(&cfg, &messages, &log_path);
    if cfg.preview > 0 {
        let n = cfg.preview.min(messages.len());
        println!("\n【预览前 {n} 条】");
        for (i, m) in messages.iter().take(n).enumerate() {
            println!("  {}. {:?}", i + 1, m);
        }
    }
    if cfg.dry_run {
        println!("\n[dry-run] 未执行任何鼠标键盘操作。");
        return 0;
    }

    if !cfg.skip_confirm {
        print!("\n确认开始？输入 YES 继续: ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        if std::io::stdin().read_line(&mut line).is_err() {
            println!("读取输入失败。");
            return 2;
        }
        if line.trim().to_uppercase() != "YES" {
            println!("已取消。");
            return 0;
        }
    }

    println!("\n【准备】请立刻切换到目标聊天窗口，让输入框获得焦点。");
    println!("      执行期间不要动鼠标键盘。");

    let mut governor = rate::for_config(&cfg);
    let mut sender = sender::Sender::new(&cfg, messages, &mut watcher, String::new(), &mut governor);
    if let Err(e) = sender.run(true, None) {
        println!("异常：{e}");
        return 1;
    }

    if cfg.save_config {
        config::save(&cfg);
    }
    println!("\n日志已写入：{}", log_path.display());
    0
}
