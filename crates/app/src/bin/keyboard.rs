#[cfg(target_os = "ios")]
#[used]
#[unsafe(link_section = "__DATA,__mod_init_func,mod_init_funcs")]
static REGISTER: extern "C" fn() = register;

#[cfg(target_os = "ios")]
extern "C" fn register() {
    clip_history_app::extensions::keyboard::register();
}

fn main() {}
