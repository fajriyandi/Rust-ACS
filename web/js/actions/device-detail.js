import { $, api, toast } from '../core/api.js';
import { state } from '../core/state.js';
import { refresh } from '../core/actions.js';
import { t } from '../core/i18n.js';

function refreshIfDetail(delay) {
  setTimeout(() => {
    if (state.page === 'detail') refresh();
  }, delay);
}

function watchPingDiagnostics(id, taskId, count = 4) {
  let attempts = 0;
  let taskProcessed = !taskId;
  const maxAttempts = Math.max(15, count + 15);

  const poll = async () => {
    if (state.page !== 'detail' || state.deviceId !== id) return;

    attempts += 1;
    try {
      const response = await api(`/api/devices/${encodeURIComponent(id)}`);
      const device = response.device;
      const params = response.parameters || [];
      const tasks = response.tasks || [];
      const prefix = device?.data_model === 'TR-181'
        ? 'Device.IP.Diagnostics.IPPing'
        : 'InternetGatewayDevice.IPPingDiagnostics';

      // Wait for the SetParameterValues task to be processed first so an old
      // "Complete" result from a previous ping is not mistaken for the new run.
      if (!taskProcessed) {
        const task = tasks.find((item) => item.id === taskId);
        if (!task || task.status === 'pending' || task.status === 'running') {
          if (attempts < maxAttempts) setTimeout(poll, 2000);
          else refreshIfDetail(0);
          return;
        }
        taskProcessed = true;
        if (task.status === 'failed' || (task.result || '').startsWith('Skipped')) {
          await refresh();
          toast(task.result || t('Ping gagal'), 'error');
          return;
        }
      }

      const diagnosticsState = params.find((p) => p.path === `${prefix}.DiagnosticsState`)?.value || '';

      if (diagnosticsState && diagnosticsState.toLowerCase() !== 'requested') {
        await refresh();
        if (diagnosticsState.toLowerCase() === 'complete') {
          const success = params.find((p) => p.path === `${prefix}.SuccessCount`)?.value || '0';
          const failure = params.find((p) => p.path === `${prefix}.FailureCount`)?.value || '0';
          toast(t('Diagnostik selesai: {success} OK / {failure} gagal', { success, failure }), failure === '0' ? 'info' : 'error');
        } else {
          toast(t('Diagnostik berstatus {status}', { status: diagnosticsState }), 'error');
        }
        return;
      }
    } catch (error) {
      console.error(error);
    }

    if (attempts < maxAttempts) {
      setTimeout(poll, 2000);
    } else {
      refreshIfDetail(0);
    }
  };

  setTimeout(poll, 3000);
}

function watchTracerouteDiagnostics(id, taskId, host) {
  let attempts = 0;
  let taskProcessed = !taskId;
  const maxAttempts = 45;

  const poll = async () => {
    if (state.page !== 'detail' || state.deviceId !== id) return;
    attempts += 1;
    try {
      const response = await api(`/api/devices/${encodeURIComponent(id)}`);
      const device = response.device;
      const params = response.parameters || [];
      const tasks = response.tasks || [];
      const prefix = device?.data_model === 'TR-181'
        ? 'Device.IP.Diagnostics.TraceRoute'
        : 'InternetGatewayDevice.TraceRouteDiagnostics';

      if (!taskProcessed) {
        const task = tasks.find((item) => item.id === taskId);
        if (!task || task.status === 'pending' || task.status === 'running') {
          if (attempts < maxAttempts) setTimeout(poll, 2000);
          else refreshIfDetail(0);
          return;
        }
        taskProcessed = true;
        if (task.status === 'failed' || task.status === 'cancelled' || (task.result || '').startsWith('Skipped')) {
          await refresh();
          toast(task.result || task.last_error || t('Traceroute gagal'), 'error');
          return;
        }
      }

      const diagnosticsState = params.find((p) => p.path === `${prefix}.DiagnosticsState`)?.value || '';
      if (diagnosticsState && diagnosticsState.toLowerCase() !== 'requested') {
        await refresh();
        toast(
          diagnosticsState.toLowerCase() === 'complete'
            ? t('Traceroute ke {host} selesai', { host })
            : t('Traceroute berstatus {status}', { status: diagnosticsState }),
          diagnosticsState.toLowerCase() === 'complete' ? 'info' : 'error'
        );
        return;
      }
    } catch (error) {
      console.error(error);
    }
    if (attempts < maxAttempts) setTimeout(poll, 2000);
    else refreshIfDetail(0);
  };
  setTimeout(poll, 3000);
}

async function openFirmwareDialog(id) {
  const dialog = $('#firmwareDialog');
  if (!dialog) {
    const url = prompt(t('Masukkan URL HTTP file firmware (.bin / .img):'));
    if (!url) return;
    const result = await api(`/api/devices/${encodeURIComponent(id)}/download`, {
      method: 'POST',
      body: JSON.stringify({ url }),
    });
    toast(result.ok
      ? t('Push firmware dikirim: {summon}', { summon: result.summon || 'OK' })
      : (result.error || t('Push firmware gagal')), result.ok ? 'info' : 'error');
    return;
  }

  dialog.dataset.deviceId = id;
  const target = $('#firmwareDialogTarget');
  if (target) target.textContent = t('Perangkat: {label}', { label: id });
  const errorEl = $('#firmwareDialogError');
  if (errorEl) errorEl.textContent = '';
  const select = $('#fw_file_id');
  const urlInput = $('#fw_url');
  if (urlInput) urlInput.value = '';
  if (select) {
    select.innerHTML = `<option value="">${t('— Pilih file firmware di ACS —')}</option>`;
    try {
      const files = await api('/api/acs/files');
      for (const file of (Array.isArray(files) ? files : [])) {
        const option = document.createElement('option');
        option.value = file._id;
        const size = Number(file.size || 0);
        option.textContent = `${file._id} · ${file.file_type || '-'} · ${size} B`;
        select.appendChild(option);
      }
    } catch (_) {}
  }
  dialog.onclick = (event) => {
    if (event.target === dialog) closeFirmwareDialog();
  };
  if (typeof dialog.showModal === 'function') dialog.showModal();
  else dialog.setAttribute('open', '');
}

function closeFirmwareDialog() {
  const dialog = $('#firmwareDialog');
  if (!dialog) return;
  if (typeof dialog.close === 'function') dialog.close();
  else dialog.removeAttribute('open');
}

async function refreshDevice(id) {
  const result = await api(`/api/devices/${encodeURIComponent(id)}/refresh`, { method: 'POST' });
  toast(result.ok
    ? t('Refresh diantrekan: {summon}', { summon: result.summon || 'OK' })
    : (result.error || t('Refresh gagal')), result.ok ? 'info' : 'error');
}

async function addTag(id) {
  const input = $('#newTagInp');
  const tag = (input?.value || '').trim();
  if (!tag) return;

  const result = await api(`/api/devices/${encodeURIComponent(id)}/tags`, {
    method: 'POST',
    body: JSON.stringify({ tag }),
  });

  if (result.ok) {
    toast(t('Tag ditambahkan'));
    await refresh();
  } else {
    toast(result.error || t('Gagal menambah tag'), 'error');
  }
}

function wanModeLabel(mode) {
  if (mode === 'IP_Routed') return t('IP_Routed (PPPoE/Route standar)');
  if (mode === 'PPPoE_Routed') return t('PPPoE_Routed (FiberHome)');
  if (mode === 'PPPoE_Bridged') return t('PPPoE_Bridged (Bridge PPP)');
  if (mode === 'IP_Bridged') return t('IP_Bridged (Bridge IP)');
  return mode;
}

function syncWanModeOptions(preferred = '') {
  const slotSelect = $('#aw_slot_type');
  const modeSelect = $('#aw_mode');
  if (!slotSelect || !modeSelect) return;
  const slotType = slotSelect.value || 'WANPPPConnection';
  let modes = [];
  try {
    const map = JSON.parse(slotSelect.dataset.wanModes || '{}');
    if (Array.isArray(map[slotType])) modes = map[slotType];
  } catch (_) {
    modes = [];
  }
  if (!modes.length) {
    modes = ['IP_Routed', 'PPPoE_Routed', 'PPPoE_Bridged', 'IP_Bridged'];
  }
  const previous = preferred || modeSelect.value || '';
  const findMode = (candidate) => modes.find((mode) => mode.toLowerCase() === candidate.toLowerCase());
  let selected = findMode(previous);
  if (!selected) {
    const isBridged = previous.toLowerCase().includes('bridged');
    const fallbackOrder = isBridged
      ? ['IP_Bridged', 'PPPoE_Bridged']
      : ['IP_Routed', 'PPPoE_Routed'];
    for (const candidate of fallbackOrder) {
      selected = findMode(candidate);
      if (selected) break;
    }
  }
  if (!selected) selected = modes[0];

  modeSelect.innerHTML = '';
  modes.forEach((mode) => {
    const option = document.createElement('option');
    option.value = mode;
    option.textContent = wanModeLabel(mode);
    modeSelect.appendChild(option);
  });
  modeSelect.value = selected;
}

export const deviceDetailActions = {
  'set-detail-tab': async (el) => {
    state.tab = el.dataset.tab || 'summary';
    await refresh();
  },

  'toggle-detail-section': (el) => {
    const section = el.dataset.section;
    if (!section) return;

    const currentlyExpanded = state.detailSections[section] !== false;
    const expanded = !currentlyExpanded;
    state.detailSections[section] = expanded;

    el.setAttribute('aria-expanded', String(expanded));
    const body = document.getElementById(`detail-section-${section}`);
    if (body) body.hidden = !expanded;
    const chevron = el.querySelector('.detail-section-chevron');
    if (chevron) chevron.classList.toggle('open', expanded);
  },

  'edit-param': async (el) => {
    const id = el.dataset.id;
    const path = el.dataset.path;
    const currentValue = el.dataset.value || '';
    const paramType = el.dataset.type || '';
    const rawValue = prompt(t('Edit parameter:\n{path}', { path }), currentValue);
    if (rawValue === null) return;

    let newValue = rawValue;
    if (/boolean/i.test(paramType)) {
      const lowered = rawValue.trim().toLowerCase();
      if (['1', 'true', 'yes', 'on', 'enable', 'enabled', 'aktif'].includes(lowered)) newValue = 'true';
      else if (['0', 'false', 'no', 'off', 'disable', 'disabled', 'nonaktif', 'mati'].includes(lowered)) newValue = 'false';
    } else if (/int|unsigned|long/i.test(paramType)) {
      newValue = rawValue.trim();
    }

    const param = { name: path, value: newValue };
    if (paramType) param.param_type = paramType;
    const result = await api(`/api/devices/${encodeURIComponent(id)}/params`, {
      method: 'POST',
      body: JSON.stringify({
        params: [param],
        summon: true,
      }),
    });

    if (result.ok) {
      toast(t('Parameter dikirim: {summon}', { summon: result.summon || 'OK' }));
      refreshIfDetail(3500);
    } else {
      toast(result.error || t('Gagal mengirim parameter'), 'error');
    }
  },

  'save-device-cr': async (el) => {
    const id = el.dataset.id;
    const result = await api(`/api/devices/${encodeURIComponent(id)}/cr-creds`, {
      method: 'POST',
      body: JSON.stringify({
        username: ($('#d_cr_user')?.value || '').trim(),
        password: ($('#d_cr_pass')?.value || '').trim(),
        push_to_modem: Boolean($('#d_cr_push')?.checked),
      }),
    });

    toast(result.ok ? (result.message || t('Kredensial disimpan')) : (result.error || t('Gagal menyimpan')), result.ok ? 'info' : 'error');
    if (result.ok) await refresh();
  },

  'toggle-panel': (el) => {
    const panel = document.getElementById(el.dataset.target);
    if (panel) panel.hidden = !panel.hidden;
  },

  'sync-wan-modes': () => {
    syncWanModeOptions();
  },

  'apply-wan-preset': (el) => {
    const preset = el.dataset.preset;
    const bindBoxes = document.querySelectorAll('.aw-bind');
    bindBoxes.forEach((checkbox) => { checkbox.checked = false; });

    const setValue = (selector, value) => {
      const input = $(selector);
      if (input) input.value = value;
    };

    if (preset === 'pppoe') {
      setValue('#aw_slot_type', 'WANPPPConnection');
      syncWanModeOptions('IP_Routed');
      setValue('#aw_svc', 'INTERNET');
      setValue('#aw_dhcp', 'true');
      bindBoxes.forEach((checkbox) => {
        if (checkbox.value.includes('LANEthernetInterfaceConfig.') || checkbox.value.endsWith('WLANConfiguration.1')) {
          checkbox.checked = true;
        }
      });
    } else if (preset === 'fh') {
      setValue('#aw_slot_type', 'WANPPPConnection');
      syncWanModeOptions('PPPoE_Routed');
      setValue('#aw_svc', 'TR069_INTERNET');
      setValue('#aw_dhcp', 'true');
      bindBoxes.forEach((checkbox) => {
        if (
          checkbox.value.endsWith('LANEthernetInterfaceConfig.1')
          || checkbox.value.endsWith('WLANConfiguration.1')
          || checkbox.value.endsWith('WLANConfiguration.5')
        ) {
          checkbox.checked = true;
        }
      });
    } else if (preset === 'bridge_ppp') {
      setValue('#aw_slot_type', 'WANPPPConnection');
      syncWanModeOptions('PPPoE_Bridged');
      setValue('#aw_svc', 'INTERNET');
      setValue('#aw_dhcp', 'false');
    } else if (preset === 'bridge_ip') {
      setValue('#aw_slot_type', 'WANIPConnection');
      syncWanModeOptions('IP_Bridged');
      setValue('#aw_svc', 'INTERNET');
      setValue('#aw_dhcp', 'false');
    }

    toast(t('Template add WAN diterapkan'));
  },

  'submit-add-wan': async (el) => {
    const id = el.dataset.id;
    const binds = [...document.querySelectorAll('.aw-bind:checked')]
      .map((checkbox) => checkbox.value)
      .join(',');
    const dhcpValue = $('#aw_dhcp')?.value || '';

    const result = await api(`/api/devices/${encodeURIComponent(id)}/add-wan`, {
      method: 'POST',
      body: JSON.stringify({
        slot_type: $('#aw_slot_type').value,
        wan_conn_dev: parseInt($('#aw_wcd').value || '1', 10),
        slot_index: parseInt($('#aw_idx').value || '1', 10),
        create_new_object: $('#aw_create').checked,
        conn_mode: $('#aw_mode').value,
        service_list: $('#aw_svc').value,
        vlan_id: $('#aw_vlan').value,
        pppoe_user: $('#aw_user').value,
        pppoe_pass: $('#aw_pass').value,
        bind_interfaces: binds,
        dhcp_enable: dhcpValue === '' ? null : dhcpValue === 'true',
      }),
    });

    toast(result.ok
      ? t('Add WAN diantrekan ({count} parameter): {summon}', { count: result.params_count, summon: result.summon || 'OK' })
      : (result.error || t('Gagal menambah WAN')), result.ok ? 'info' : 'error');
  },

  'open-add-port-mapping': () => {
    const panel = $('#addPortForwardBox');
    if (!panel) return;
    const setValue = (selector, value) => {
      const field = $(selector);
      if (field) field.value = value;
    };
    setValue('#pf_edit_object', '');
    setValue('#pf_name', '');
    setValue('#pf_proto', 'TCP');
    setValue('#pf_client', '');
    setValue('#pf_ext', '');
    setValue('#pf_ext_end', '');
    setValue('#pf_int', '');
    setValue('#pf_int_end', '');
    setValue('#pf_remote', '');
    const enabledBox = $('#pf_enabled');
    if (enabledBox) enabledBox.checked = true;
    const title = $('#pf_panel_title');
    if (title) title.textContent = t('Tambah aturan port forwarding');
    const btn = $('#pf_submit_btn');
    if (btn) btn.textContent = t('Kirim Add Port Forwarding & Summon');
    panel.hidden = false;
    panel.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
  },

  'edit-port-mapping': (el) => {
    const panel = $('#addPortForwardBox');
    if (!panel) return;
    const setValue = (selector, value) => {
      const field = $(selector);
      if (field) field.value = value;
    };
    const data = el.dataset;
    setValue('#pf_edit_object', data.object || '');
    setValue('#pf_wan', data.wan || '');
    setValue('#pf_name', data.name || '');
    setValue('#pf_proto', data.proto || 'TCP');
    setValue('#pf_client', data.client || '');
    setValue('#pf_ext', data.ext || '');
    setValue('#pf_ext_end', data.extEnd || '');
    setValue('#pf_int', data.int || '');
    setValue('#pf_int_end', data.intEnd || '');
    setValue('#pf_remote', data.remote || '');
    const enabledBox = $('#pf_enabled');
    if (enabledBox) enabledBox.checked = data.enabled !== '0';
    const title = $('#pf_panel_title');
    if (title) title.textContent = t('Edit aturan port forwarding: {name}', { name: data.name || data.object || '' });
    const btn = $('#pf_submit_btn');
    if (btn) btn.textContent = t('Simpan Perubahan & Summon');
    panel.hidden = false;
    panel.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
  },

  'delete-port-mapping': async (el) => {
    const id = el.dataset.id;
    const objectName = el.dataset.object || '';
    const label = el.dataset.label || objectName;
    if (!confirm(t('Hapus aturan port forwarding "{label}"?', { label }))) return;

    const result = await api(`/api/devices/${encodeURIComponent(id)}/delete-object`, {
      method: 'POST',
      body: JSON.stringify({ object_name: objectName }),
    });

    if (result.ok) {
      toast(t('Hapus Port Forwarding dikirim: {summon}', { summon: result.summon || 'OK' }));
      refreshIfDetail(6000);
      refreshIfDetail(14000);
    } else {
      toast(result.error || t('Gagal menghapus port forwarding'), 'error');
    }
  },

  'submit-add-port-mapping': async (el) => {
    const id = el.dataset.id;
    const editObject = ($('#pf_edit_object')?.value || '').trim();
    const extPort = parseInt($('#pf_ext')?.value || '', 10);
    const intPort = parseInt($('#pf_int')?.value || '', 10);
    const client = ($('#pf_client')?.value || '').trim();
    const extEndRaw = ($('#pf_ext_end')?.value || '').trim();
    const intEndRaw = ($('#pf_int_end')?.value || '').trim();

    if (!client) {
      toast(t('Isi IP tujuan internal terlebih dahulu'), 'error');
      $('#pf_client')?.focus();
      return;
    }
    if (!Number.isFinite(extPort) || extPort < 1 || extPort > 65535
      || !Number.isFinite(intPort) || intPort < 1 || intPort > 65535) {
      toast(t('Port eksternal dan internal harus 1–65535'), 'error');
      return;
    }

    const payload = {
      wan_base: $('#pf_wan')?.value || '',
      object_path: editObject || null,
      description: ($('#pf_name')?.value || '').trim(),
      protocol: $('#pf_proto')?.value || 'TCP',
      external_port: extPort,
      internal_port: intPort,
      internal_client: client,
      external_port_end: extEndRaw ? parseInt(extEndRaw, 10) : null,
      internal_port_end: intEndRaw ? parseInt(intEndRaw, 10) : null,
      remote_host: ($('#pf_remote')?.value || '').trim(),
      enabled: Boolean($('#pf_enabled')?.checked),
    };

    const endpoint = editObject ? 'update-port-mapping' : 'add-port-mapping';
    const result = await api(`/api/devices/${encodeURIComponent(id)}/${endpoint}`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });

    if (result.ok) {
      toast(t('{action} Port Forwarding diantrekan ({count} parameter): {summon}', { action: editObject ? t('Update') : t('Add'), count: result.params_count, summon: result.summon || 'OK' }));
      const panel = $('#addPortForwardBox');
      if (panel) panel.hidden = true;
      refreshIfDetail(6000);
      refreshIfDetail(14000);
    } else {
      toast(result.error || (editObject ? t('Gagal mengubah port forwarding') : t('Gagal menambah port forwarding')), 'error');
    }
  },

  'delete-wan': async (el) => {
    const id = el.dataset.id;
    const objectName = el.dataset.object;
    if (!confirm(t('Yakin hapus slot WAN ini?') + '\n' + objectName)) return;

    const result = await api(`/api/devices/${encodeURIComponent(id)}/delete-object`, {
      method: 'POST',
      body: JSON.stringify({ object_name: objectName }),
    });

    if (result.ok) {
      toast(t('DeleteObject dikirim: {summon}', { summon: result.summon || 'OK' }));
      refreshIfDetail(3500);
    } else {
      toast(result.error || t('Gagal menghapus WAN'), 'error');
    }
  },

  'fill-hotspot-preset': () => {
    const setValue = (selector, value) => {
      const input = $(selector);
      if (input) input.value = value;
    };
    setValue('#qw_slot', '2');
    setValue('#qw_en', 'true');
    setValue('#qw_sec', 'None');
    setValue('#qw_pass', '');
    if (!$('#qw_ssid')?.value) setValue('#qw_ssid', 'HOTSPOT');
    toast(t('Preset hotspot diterapkan'));
  },

  'submit-quick-wlan': async (el) => {
    const id = el.dataset.id;
    const slot = parseInt($('#qw_slot')?.value || '2', 10);
    const enable = $('#qw_en')?.value || 'true';
    const ssid = ($('#qw_ssid')?.value || '').trim();
    const security = $('#qw_sec')?.value || 'None';
    const password = ($('#qw_pass')?.value || '').trim();
    const base = `InternetGatewayDevice.LANDevice.1.WLANConfiguration.${slot}`;

    const updates = [
      { name: `${base}.Enable`, value: enable, param_type: 'xsd:boolean' },
      { name: `${base}.BeaconType`, value: security, param_type: 'xsd:string' },
    ];
    if (ssid) updates.push({ name: `${base}.SSID`, value: ssid, param_type: 'xsd:string' });
    if (security !== 'None' && security !== 'Basic' && password) {
      updates.push({ name: `${base}.PreSharedKey.1.KeyPassphrase`, value: password, param_type: 'xsd:string' });
    }

    const result = await api(`/api/devices/${encodeURIComponent(id)}/params`, {
      method: 'POST',
      body: JSON.stringify({ params: updates, summon: true }),
    });

    if (result.ok) {
      toast(t('WLAN {slot} diantrekan ({count} parameter): {summon}', { slot, count: updates.length, summon: result.summon || 'OK' }));
      const panel = $('#quickWlanBox');
      if (panel) panel.hidden = true;
      setTimeout(() => refreshDevice(id), 3500);
    } else {
      toast(result.error || t('Gagal mengubah WLAN'), 'error');
    }
  },

  'submit-quick-user': async (el) => {
    const id = el.dataset.id;
    const vendor = el.dataset.vendor;
    const role = $('#u_role').value;
    const username = ($('#u_name').value || '').trim();
    const password = ($('#u_pass').value || '').trim();

    if (!username && !password) {
      toast(t('Isi username atau password baru terlebih dahulu'));
      return;
    }

    const detected = state.detectedUserPaths || [];
    const pickPath = (candidates) => candidates.find((candidate) => detected.includes(candidate)) || candidates[0];
    const updates = [];

    if (role === 'wan') {
      const userCandidates = [
        'InternetGatewayDevice.X_TDTC_UserInterface.X_TDTC_WebUserInfo.WanUserName',
      ];
      const passCandidates = [
        'InternetGatewayDevice.X_TDTC_UserInterface.X_TDTC_WebUserInfo.WanUserPassword',
      ];
      if (username) updates.push({ name: pickPath(userCandidates), value: username });
      if (password) updates.push({ name: pickPath(passCandidates), value: password });
    } else if (role === 'super') {
      if (vendor === 'fiberhome') {
        const enablePath = pickPath([
          'InternetGatewayDevice.DeviceInfo.X_FH_Account.X_FH_WebUserInfo.Enable',
          'InternetGatewayDevice.X_FH_Account.X_FH_WebUserInfo.Enable',
        ]);
        if (detected.includes(enablePath)) {
          updates.push({ name: enablePath, value: 'true', param_type: 'xsd:boolean' });
        }
      }
      const userCandidates = vendor === 'huawei'
        ? ['InternetGatewayDevice.UserInterface.X_HW_WebUserInfo.2.UserName']
        : vendor === 'fiberhome'
          ? [
              'InternetGatewayDevice.DeviceInfo.X_FH_Account.X_FH_WebUserInfo.WebSuperUsername',
              'InternetGatewayDevice.X_FH_Account.X_FH_WebUserInfo.WebSuperUsername',
            ]
          : [
              'InternetGatewayDevice.X_TDTC_UserInterface.X_TDTC_WebUserInfo.AdminName',
              'InternetGatewayDevice.UserInterface.X_HW_WebUserInfo.2.UserName',
              'InternetGatewayDevice.DeviceInfo.X_CT-COM_TeleComAccount.UserName',
              'InternetGatewayDevice.DeviceInfo.X_CT-COM_TeleComAccount.Username',
              'InternetGatewayDevice.DeviceInfo.X_CMCC_TeleComAccount.Username',
              'InternetGatewayDevice.UserInterface.X_ZTE-COM_WebUserInfo.UserName',
              'InternetGatewayDevice.X_CU_Function.Web.AdminName',
              'InternetGatewayDevice.User.1.Username',
            ];
      const passCandidates = vendor === 'huawei'
        ? ['InternetGatewayDevice.UserInterface.X_HW_WebUserInfo.2.Password']
        : vendor === 'fiberhome'
          ? [
              'InternetGatewayDevice.DeviceInfo.X_FH_Account.X_FH_WebUserInfo.WebSuperPassword',
              'InternetGatewayDevice.X_FH_Account.X_FH_WebUserInfo.WebSuperPassword',
            ]
          : [
              'InternetGatewayDevice.X_TDTC_UserInterface.X_TDTC_WebUserInfo.AdminPassword',
              'InternetGatewayDevice.UserInterface.X_HW_WebUserInfo.2.Password',
              'InternetGatewayDevice.DeviceInfo.X_CT-COM_TeleComAccount.Password',
              'InternetGatewayDevice.DeviceInfo.X_CMCC_TeleComAccount.Password',
              'InternetGatewayDevice.UserInterface.X_ZTE-COM_WebUserInfo.UserPassword',
              'InternetGatewayDevice.X_CU_Function.Web.AdminPassword',
              'InternetGatewayDevice.User.1.Password',
            ];

      if (username) updates.push({ name: pickPath(userCandidates), value: username });
      if (password) updates.push({ name: pickPath(passCandidates), value: password });
    } else {
      if (vendor === 'fiberhome') {
        const enablePath = pickPath([
          'InternetGatewayDevice.DeviceInfo.X_FH_Account.X_FH_WebUserInfo.UserEnable',
          'InternetGatewayDevice.X_FH_Account.X_FH_WebUserInfo.UserEnable',
        ]);
        if (detected.includes(enablePath)) {
          updates.push({ name: enablePath, value: 'true', param_type: 'xsd:boolean' });
        }
      }
      const userCandidates = vendor === 'huawei'
        ? ['InternetGatewayDevice.UserInterface.X_HW_WebUserInfo.1.UserName']
        : vendor === 'fiberhome'
          ? [
              'InternetGatewayDevice.DeviceInfo.X_FH_Account.X_FH_WebUserInfo.WebUsername',
              'InternetGatewayDevice.X_FH_Account.X_FH_WebUserInfo.WebUsername',
            ]
          : [
              'InternetGatewayDevice.X_TDTC_UserInterface.X_TDTC_WebUserInfo.UserName',
              'InternetGatewayDevice.UserInterface.X_HW_WebUserInfo.1.UserName',
              'InternetGatewayDevice.X_CT-COM_UserInfo.UserName',
              'InternetGatewayDevice.X_CU_Function.Web.UserName',
              'InternetGatewayDevice.UserInterface.X_ZTE-COM_WebUserInfo.UserName',
              'InternetGatewayDevice.User.2.Username',
            ];
      const passCandidates = vendor === 'huawei'
        ? ['InternetGatewayDevice.UserInterface.X_HW_WebUserInfo.1.Password']
        : vendor === 'fiberhome'
          ? [
              'InternetGatewayDevice.DeviceInfo.X_FH_Account.X_FH_WebUserInfo.WebPassword',
              'InternetGatewayDevice.X_FH_Account.X_FH_WebUserInfo.WebPassword',
            ]
          : [
              'InternetGatewayDevice.X_TDTC_UserInterface.X_TDTC_WebUserInfo.UserPassword',
              'InternetGatewayDevice.UserInterface.X_HW_WebUserInfo.1.Password',
              'InternetGatewayDevice.X_CU_Function.Web.UserPassword',
              'InternetGatewayDevice.UserInterface.X_ZTE-COM_WebUserInfo.UserPassword',
              'InternetGatewayDevice.User.2.Password',
            ];

      if (username) updates.push({ name: pickPath(userCandidates), value: username });
      if (password) updates.push({ name: pickPath(passCandidates), value: password });
    }

    const result = await api(`/api/devices/${encodeURIComponent(id)}/params`, {
      method: 'POST',
      body: JSON.stringify({ params: updates, summon: true }),
    });

    if (result.ok) {
      toast(t('Login web GUI ONT dikirim ({count} parameter): {summon}', { count: updates.length, summon: result.summon || 'OK' }));
      refreshIfDetail(3500);
    } else {
      toast(result.error || t('Gagal mengubah akun'), 'error');
    }
  },

  'set-wan-access': async (el) => {
    const id = el.dataset.id;
    const enable = el.dataset.enable === 'true';
    const confirmed = confirm(enable
      ? t('Yakin mengaktifkan remote access web GUI via WAN pada ONT ini?\n\nGunakan password admin yang kuat.')
      : t('Yakin menonaktifkan remote access web GUI via WAN pada ONT ini?'));
    if (!confirmed) return;

    const result = await api(`/api/devices/${encodeURIComponent(id)}/wan-access`, {
      method: 'POST',
      body: JSON.stringify({ enable, summon: true }),
    });
    if (result.ok) {
      toast(result.message || t('Remote access via WAN diantrekan'));
      refreshIfDetail(3500);
    } else {
      toast(result.error || t('Gagal mengubah remote access via WAN'), 'error');
    }
  },

  'refresh-wan-access': async (el) => {
    const id = el.dataset.id;
    const result = await api(`/api/devices/${encodeURIComponent(id)}/wan-access/refresh`, {
      method: 'POST',
    });
    if (result.ok) {
      toast(t('Refresh parameter remote access diantrekan: {summon}', { summon: result.summon || 'OK' }));
      refreshIfDetail(3500);
    } else {
      toast(result.error || t('Refresh remote access gagal'), 'error');
    }
  },

  'run-ping': async (el) => {
    const id = el.dataset.id;
    const host = ($('#pg_host').value || '8.8.8.8').trim();
    const rawCount = parseInt($('#pg_cnt').value || '4', 10);
    const count = Number.isFinite(rawCount) ? Math.min(100, Math.max(1, rawCount)) : 4;
    toast(t('Menjalankan ping ke {host} dari ONT...', { host }));

    const result = await api(`/api/devices/${encodeURIComponent(id)}/ping`, {
      method: 'POST',
      body: JSON.stringify({ host, count }),
    });

    if (result.ok) {
      toast(t('Ping dikirim ({summon}). Menunggu hasil diagnostik...', { summon: result.summon || 'OK' }));
      watchPingDiagnostics(id, result.task_id, count);
    } else {
      toast(result.error || t('Ping gagal'), 'error');
    }
  },

  'run-traceroute': async (el) => {
    const id = el.dataset.id;
    const host = ($('#tr_host')?.value || '8.8.8.8').trim();
    const maxHops = parseInt($('#tr_hops')?.value || '30', 10);
    const tries = parseInt($('#tr_tries')?.value || '3', 10);
    const timeoutMs = parseInt($('#tr_timeout')?.value || '5000', 10);
    if (!host) {
      toast(t('Host tujuan traceroute wajib diisi'), 'error');
      return;
    }
    toast(t('Menjalankan traceroute ke {host} dari ONT...', { host }));
    const result = await api(`/api/devices/${encodeURIComponent(id)}/traceroute`, {
      method: 'POST',
      body: JSON.stringify({
        host,
        max_hops: Number.isFinite(maxHops) ? maxHops : 30,
        tries: Number.isFinite(tries) ? tries : 3,
        timeout_ms: Number.isFinite(timeoutMs) ? timeoutMs : 5000,
      }),
    });
    if (result.ok) {
      toast(t('Traceroute dikirim ({summon}). Menunggu hasil diagnostik...', { summon: result.summon || 'OK' }));
      watchTracerouteDiagnostics(id, result.task_id, host);
    } else {
      toast(result.error || t('Traceroute gagal'), 'error');
    }
  },

  'cancel-task': async (el) => {
    const id = el.dataset.id;
    if (!id) return;
    if (!confirm(t('Batalkan task ini?'))) return;
    const result = await api(`/api/tasks/${encodeURIComponent(id)}`, { method: 'DELETE' });
    if (result.ok) {
      toast(t('Task dibatalkan'));
      await refresh();
    } else {
      toast(result.error || t('Gagal membatalkan task'), 'error');
    }
  },

  'clear-device-tasks': async (el) => {
    const id = el.dataset.id;
    if (!id) return;
    if (!confirm(t('Batalkan semua task pending untuk perangkat ini?'))) return;
    const result = await api(`/api/devices/${encodeURIComponent(id)}/tasks/clear`, {
      method: 'POST',
      body: JSON.stringify({}),
    });
    if (result.ok) {
      toast(t('{count} task pending dibatalkan', { count: result.cancelled ?? 0 }));
      await refresh();
    } else {
      toast(result.error || t('Gagal membersihkan task'), 'error');
    }
  },

  'save-param-attributes': async (el) => {
    const id = el.dataset.id;
    const path = ($('#attr_path')?.value || '').trim();
    if (!path) {
      toast(t('Parameter Path wajib diisi'), 'error');
      $('#attr_path')?.focus();
      return;
    }
    const notification = parseInt($('#attr_notification')?.value || '0', 10) || 0;
    const notificationChange = Boolean($('#attr_change')?.checked);
    const accessList = ($('#attr_access')?.value || '')
      .split(',')
      .map((item) => item.trim())
      .filter(Boolean);
    const result = await api(`/api/devices/${encodeURIComponent(id)}/attributes`, {
      method: 'POST',
      body: JSON.stringify({
        summon: true,
        attributes: {
          [path]: {
            notification,
            notificationChange,
            accessList,
          },
        },
      }),
    });
    if (result.ok) {
      toast(t('SetParameterAttributes dikirim: {summon}', { summon: result.summon || 'OK' }));
      refreshIfDetail(4000);
    } else {
      toast(result.error || t('Gagal mengirim SetParameterAttributes'), 'error');
    }
  },

  'add-tag': (el) => addTag(el.dataset.id),

  'remove-tag': async (el) => {
    const id = el.dataset.id;
    const tag = el.dataset.tag;
    await fetch(`/api/devices/${encodeURIComponent(id)}/tags/${encodeURIComponent(tag)}`, {
      method: 'DELETE',
    });
    toast(t('Tag dihapus'));
    await refresh();
  },

  'refresh-device': async (el) => {
    await refreshDevice(el.dataset.id);
  },

  'full-scan-device': async (el) => {
    const id = el.dataset.id;
    toast(t('Memulai full scan root parameter ONU...'));
    const result = await api(`/api/devices/${encodeURIComponent(id)}/full-scan`, { method: 'POST' });
    if (result.ok) {
      toast(t('Full scan ({root}) diantrekan: {summon}', { root: result.root, summon: result.summon || 'OK' }));
      refreshIfDetail(5000);
    } else {
      toast(result.error || t('Full scan gagal'), 'error');
    }
  },

  'push-firmware': async (el) => {
    await openFirmwareDialog(el.dataset.id);
  },

  'close-firmware-dialog': () => {
    closeFirmwareDialog();
  },

  'submit-push-firmware': async () => {
    const dialog = $('#firmwareDialog');
    const id = dialog?.dataset.deviceId;
    const errorEl = $('#firmwareDialogError');
    if (!id) return;
    const fileId = ($('#fw_file_id')?.value || '').trim();
    const url = ($('#fw_url')?.value || '').trim();
    if (!fileId && !url) {
      if (errorEl) errorEl.textContent = t('Pilih file firmware di ACS atau isi URL manual');
      return;
    }
    if (errorEl) errorEl.textContent = '';
    const payload = fileId ? { file_id: fileId } : { url };
    const result = await api(`/api/devices/${encodeURIComponent(id)}/download`, {
      method: 'POST',
      body: JSON.stringify(payload),
    });
    if (result.ok) {
      closeFirmwareDialog();
      toast(t('Push firmware dikirim: {summon}', { summon: result.summon || 'OK' }));
      refreshIfDetail(4000);
    } else if (errorEl) {
      errorEl.textContent = result.error || t('Push firmware gagal');
    } else {
      toast(result.error || t('Push firmware gagal'), 'error');
    }
  },

  'reboot-device': async (el) => {
    const id = el.dataset.id;
    if (!confirm(t('Yakin reboot ONT ini?'))) return;

    const result = await api(`/api/devices/${encodeURIComponent(id)}/reboot`, { method: 'POST' });
    toast(result.ok
      ? t('Reboot diantrekan: {summon}', { summon: result.summon || 'OK' })
      : (result.error || t('Reboot gagal')), result.ok ? 'info' : 'error');
  },

  'factory-reset-device': async (el) => {
    const id = el.dataset.id;
    if (!confirm(t('PERINGATAN: factory reset akan menghapus semua pengaturan modem. Lanjutkan?'))) return;

    const result = await api(`/api/devices/${encodeURIComponent(id)}/factory-reset`, { method: 'POST' });
    toast(result.ok
      ? t('Factory reset dikirim: {summon}', { summon: result.summon || 'OK' })
      : (result.error || t('Factory reset gagal')), result.ok ? 'info' : 'error');
  },

  'filter-params': (el) => {
    const query = el.value.toLowerCase();
    document.querySelectorAll('#pTable tbody tr').forEach((row) => {
      row.style.display = row.textContent.toLowerCase().includes(query) ? '' : 'none';
    });
  },
};
