use windows::core::{w, BSTR, PCWSTR, VARIANT};
use windows::Win32::System::Com::{
    CoCreateInstance, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};

pub(super) unsafe fn init_wmi() -> Option<IWbemServices> {
    let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
    let ns = BSTR::from("ROOT\\WMI");
    let svc = locator
        .ConnectServer(
            &ns,
            &BSTR::default(),
            &BSTR::default(),
            &BSTR::default(),
            0,
            &BSTR::default(),
            None,
        )
        .ok()?;
    let _ = CoSetProxyBlanket(
        &svc,
        RPC_C_AUTHN_WINNT,
        RPC_C_AUTHZ_NONE,
        PCWSTR::null(),
        RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
        None,
        EOAC_NONE,
    );
    Some(svc)
}

pub(super) fn get_brightness_wmi(wmi: &Option<IWbemServices>) -> Option<u8> {
    let svc = wmi.as_ref()?;
    unsafe {
        let enum_obj = svc
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from("SELECT CurrentBrightness FROM WmiMonitorBrightness"),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .ok()?;
        let mut objs: [Option<IWbemClassObject>; 1] = [None];
        let mut returned = 0u32;
        if enum_obj
            .Next(WBEM_INFINITE, &mut objs, &mut returned)
            .is_err()
            || returned == 0
        {
            return None;
        }
        let obj = objs[0].as_ref()?;
        let mut var = VARIANT::default();
        obj.Get(w!("CurrentBrightness"), 0, &mut var, None, None)
            .ok()?;
        let val = var.to_string().parse::<u32>().ok()?;
        Some(val.min(100) as u8)
    }
}

pub(super) fn set_brightness_wmi(wmi: &Option<IWbemServices>, val: u8) -> bool {
    let Some(svc) = wmi.as_ref() else {
        return false;
    };
    unsafe {
        let Ok(enum_obj) = svc.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from("SELECT __PATH FROM WmiMonitorBrightnessMethods"),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        ) else {
            return false;
        };
        let mut objs: [Option<IWbemClassObject>; 1] = [None];
        let mut returned = 0u32;
        if enum_obj
            .Next(WBEM_INFINITE, &mut objs, &mut returned)
            .is_err()
            || returned == 0
        {
            return false;
        }
        let Some(inst) = objs[0].as_ref() else {
            return false;
        };
        let mut path_var = VARIANT::default();
        if inst
            .Get(w!("__PATH"), 0, &mut path_var, None, None)
            .is_err()
        {
            return false;
        }
        let path_bstr = BSTR::from(path_var.to_string());

        let mut class_obj = None;
        if svc
            .GetObject(
                &BSTR::from("WmiMonitorBrightnessMethods"),
                Default::default(),
                None,
                Some(&mut class_obj),
                None,
            )
            .is_err()
        {
            return false;
        }
        let Some(class_obj) = class_obj else {
            return false;
        };
        let mut in_sig = None;
        if class_obj
            .GetMethod(w!("WmiSetBrightness"), 0, &mut in_sig, std::ptr::null_mut())
            .is_err()
        {
            return false;
        }
        let Some(in_sig) = in_sig else {
            return false;
        };
        let Ok(in_params) = in_sig.SpawnInstance(0) else {
            return false;
        };

        let timeout_var = VARIANT::from(1i32);
        let _ = in_params.Put(w!("Timeout"), 0, &timeout_var, 0);

        let bright_var = VARIANT::from(val.min(100));
        let _ = in_params.Put(w!("Brightness"), 0, &bright_var, 0);

        svc.ExecMethod(
            &path_bstr,
            &BSTR::from("WmiSetBrightness"),
            Default::default(),
            None,
            &in_params,
            None,
            None,
        )
        .is_ok()
    }
}
