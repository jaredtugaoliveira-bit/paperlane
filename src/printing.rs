//! Printing support.
//!
//! The app shows its own small dialog for page range and copies, then hands over to the
//! operating system's printer chooser and spools each rendered page as a print job.
//! On Windows this is done directly through the print dialog (comdlg32) and GDI, so it
//! works without any extra PDF software being installed.

use hayro::hayro_syntax::Pdf;

/// A validated print request coming from the app's print dialog.
#[derive(Debug, Clone)]
pub struct PrintRequest {
    /// Zero-based page indices in the order they should be printed.
    pub pages: Vec<usize>,
    pub copies: u32,
    /// Clockwise rotation in degrees applied to every page (matches what the reader shows).
    pub rotation: u16,
    pub doc_name: String,
    /// Native window handle of the app window, used as the owner of the system print dialog.
    pub owner_hwnd: isize,
}

#[derive(Debug)]
pub enum PrintOutcome {
    Printed {
        printer: String,
        sheets: usize,
        copies: u32,
    },
    Cancelled,
    Failed(String),
}

/// Name of the default printer, shown in the print dialog before the system chooser opens.
pub fn default_printer_name() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        win::default_printer_name()
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Show the system print dialog, then print the requested pages to the chosen printer.
pub fn print(pdf: &Pdf, request: &PrintRequest) -> PrintOutcome {
    #[cfg(target_os = "windows")]
    {
        win::print_with_dialog(pdf, request)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (pdf, request);
        PrintOutcome::Failed(
            "Printing straight to a printer is only available in the Windows version of Paperlane. \
             You can still export or print the PDF from another PDF app on this system."
                .to_owned(),
        )
    }
}

/// Print to a named printer and send the output to `output` instead of paper.
/// Used by the automated printing check (for example with "Microsoft Print to PDF").
#[cfg(all(test, target_os = "windows"))]
pub fn print_to_file(
    pdf: &Pdf,
    pages: &[usize],
    copies: u32,
    rotation: u16,
    doc_name: &str,
    printer: &str,
    output: &std::path::Path,
) -> Result<(), String> {
    win::print_to_file(pdf, pages, copies, rotation, doc_name, printer, output)
}

#[cfg(target_os = "windows")]
mod win {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::{null, null_mut};

    use hayro::hayro_syntax::Pdf;

    use super::{PrintOutcome, PrintRequest};
    use crate::pdf::render_page_rgba;

    type Hwnd = *mut c_void;
    type Hdc = *mut c_void;
    type Hglobal = *mut c_void;
    type Hinstance = *mut c_void;
    type Bool = i32;
    type Lparam = isize;

    const PD_NOSELECTION: u32 = 0x0000_0004;
    const PD_NOPAGENUMS: u32 = 0x0000_0008;
    const PD_RETURNDC: u32 = 0x0000_0100;
    const PD_HIDEPRINTTOFILE: u32 = 0x0010_0000;

    const HORZRES: i32 = 8;
    const VERTRES: i32 = 10;
    const LOGPIXELSX: i32 = 88;
    const LOGPIXELSY: i32 = 90;
    const BI_RGB: u32 = 0;
    const DIB_RGB_COLORS: u32 = 0;
    const SRCCOPY: u32 = 0x00CC_0020;
    const HALFTONE: i32 = 4;

    /// The win32 `PRINTDLGW` structure.
    #[repr(C)]
    struct PrintDlgData {
        l_struct_size: u32,
        hwnd_owner: Hwnd,
        h_dev_mode: Hglobal,
        h_dev_names: Hglobal,
        h_dc: Hdc,
        flags: u32,
        n_from_page: u16,
        n_to_page: u16,
        n_min_page: u16,
        n_max_page: u16,
        n_copies: u16,
        h_instance: Hinstance,
        l_cust_data: Lparam,
        lpfn_print_hook: *mut c_void,
        lpfn_setup_hook: *mut c_void,
        lp_print_template_name: *const u16,
        lp_setup_template_name: *const u16,
        h_print_template: Hglobal,
        h_setup_template: Hglobal,
    }

    impl PrintDlgData {
        fn new(owner: Hwnd, flags: u32) -> Self {
            Self {
                l_struct_size: std::mem::size_of::<PrintDlgData>() as u32,
                hwnd_owner: owner,
                h_dev_mode: null_mut(),
                h_dev_names: null_mut(),
                h_dc: null_mut(),
                flags,
                n_from_page: 0,
                n_to_page: 0,
                n_min_page: 0,
                n_max_page: 0,
                n_copies: 0,
                h_instance: null_mut(),
                l_cust_data: 0,
                lpfn_print_hook: null_mut(),
                lpfn_setup_hook: null_mut(),
                lp_print_template_name: null(),
                lp_setup_template_name: null(),
                h_print_template: null_mut(),
                h_setup_template: null_mut(),
            }
        }
    }

    /// The win32 `DOCINFOW` structure.
    #[repr(C)]
    struct DocInfoW {
        cb_size: i32,
        lpsz_doc_name: *const u16,
        lpsz_output: *const u16,
        lpsz_datatype: *const u16,
        fw_type: u32,
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    struct RgbQuad {
        rgb_blue: u8,
        rgb_green: u8,
        rgb_red: u8,
        rgb_reserved: u8,
    }

    #[repr(C)]
    struct BitmapInfo {
        bmi_header: BitmapInfoHeader,
        bmi_colors: [RgbQuad; 1],
    }

    #[link(name = "comdlg32")]
    extern "system" {
        #[link_name = "PrintDlgW"]
        fn print_dlg_w(print_dlg: *mut PrintDlgData) -> Bool;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn StartDocW(hdc: Hdc, doc_info: *const DocInfoW) -> i32;
        fn StartPage(hdc: Hdc) -> i32;
        fn EndPage(hdc: Hdc) -> i32;
        fn EndDoc(hdc: Hdc) -> i32;
        fn AbortDoc(hdc: Hdc) -> i32;
        fn DeleteDC(hdc: Hdc) -> Bool;
        #[cfg(test)]
        fn CreateDCW(
            driver: *const u16,
            device: *const u16,
            output: *const u16,
            init_data: *const c_void,
        ) -> Hdc;
        fn GetDeviceCaps(hdc: Hdc, index: i32) -> i32;
        fn SetStretchBltMode(hdc: Hdc, mode: i32) -> i32;
        fn SetBrushOrgEx(hdc: Hdc, x: i32, y: i32, previous: *mut c_void) -> Bool;
        #[allow(clippy::too_many_arguments)]
        fn StretchDIBits(
            hdc: Hdc,
            x_dest: i32,
            y_dest: i32,
            dest_width: i32,
            dest_height: i32,
            x_src: i32,
            y_src: i32,
            src_width: i32,
            src_height: i32,
            bits: *const c_void,
            bmi: *const BitmapInfo,
            usage: u32,
            rop: u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalLock(mem: Hglobal) -> *mut c_void;
        fn GlobalUnlock(mem: Hglobal) -> Bool;
        fn GlobalFree(mem: Hglobal) -> Hglobal;
        fn GetLastError() -> u32;
    }

    #[link(name = "winspool")]
    extern "system" {
        fn GetDefaultPrinterW(buffer: *mut u16, size: *mut u32) -> Bool;
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn last_error() -> u32 {
        unsafe { GetLastError() }
    }

    pub fn default_printer_name() -> Option<String> {
        unsafe {
            let mut needed: u32 = 0;
            GetDefaultPrinterW(null_mut(), &mut needed);
            if needed == 0 {
                return None;
            }
            let mut buffer = vec![0u16; needed as usize];
            if GetDefaultPrinterW(buffer.as_mut_ptr(), &mut needed) == 0 {
                return None;
            }
            let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
            Some(String::from_utf16_lossy(&buffer[..end]))
        }
    }

    /// Reads the printer's device name out of the `DEVNAMES` block returned by the print dialog.
    unsafe fn printer_from_dev_names(h_dev_names: Hglobal) -> Option<String> {
        if h_dev_names.is_null() {
            return None;
        }
        let base = GlobalLock(h_dev_names) as *const u16;
        if base.is_null() {
            return None;
        }
        // DEVNAMES starts with four WORD offsets: driver, device, output port, default flag.
        let device_offset = *base.add(1) as usize;
        let mut name = String::new();
        let mut i = 0usize;
        loop {
            let ch = *base.add(device_offset + i);
            if ch == 0 {
                break;
            }
            name.push(char::from_u32(ch as u32).unwrap_or('\u{fffd}'));
            i += 1;
            if i > 1024 {
                break;
            }
        }
        GlobalUnlock(h_dev_names);
        if name.is_empty() {
            None
        } else {
            Some(name)
        }
    }

    pub fn print_with_dialog(pdf: &Pdf, request: &PrintRequest) -> PrintOutcome {
        if request.pages.is_empty() {
            return PrintOutcome::Failed("There are no pages selected to print.".to_owned());
        }
        let mut pd = PrintDlgData::new(
            request.owner_hwnd as Hwnd,
            PD_RETURNDC | PD_NOSELECTION | PD_NOPAGENUMS | PD_HIDEPRINTTOFILE,
        );
        let accepted = unsafe { print_dlg_w(&mut pd) };
        if accepted == 0 {
            unsafe {
                if !pd.h_dev_mode.is_null() {
                    GlobalFree(pd.h_dev_mode);
                }
                if !pd.h_dev_names.is_null() {
                    GlobalFree(pd.h_dev_names);
                }
            }
            return PrintOutcome::Cancelled;
        }

        let printer = unsafe { printer_from_dev_names(pd.h_dev_names) }
            .or_else(default_printer_name)
            .unwrap_or_else(|| "the printer".to_owned());

        if pd.h_dc.is_null() {
            unsafe {
                if !pd.h_dev_mode.is_null() {
                    GlobalFree(pd.h_dev_mode);
                }
                if !pd.h_dev_names.is_null() {
                    GlobalFree(pd.h_dev_names);
                }
            }
            return PrintOutcome::Failed(
                "Windows didn't return a printer to draw on. Check that the printer is available and try again."
                    .to_owned(),
            );
        }

        let result = spool(
            pd.h_dc,
            pdf,
            &request.pages,
            request.copies.max(1),
            request.rotation,
            &request.doc_name,
            None,
        );

        unsafe {
            DeleteDC(pd.h_dc);
            if !pd.h_dev_mode.is_null() {
                GlobalFree(pd.h_dev_mode);
            }
            if !pd.h_dev_names.is_null() {
                GlobalFree(pd.h_dev_names);
            }
        }

        match result {
            Ok(()) => PrintOutcome::Printed {
                printer,
                sheets: request.pages.len(),
                copies: request.copies.max(1),
            },
            Err(message) => PrintOutcome::Failed(message),
        }
    }

    #[cfg(test)]
    pub fn print_to_file(
        pdf: &Pdf,
        pages: &[usize],
        copies: u32,
        rotation: u16,
        doc_name: &str,
        printer: &str,
        output: &Path,
    ) -> Result<(), String> {
        let driver = wide("WINSPOOL");
        let device = wide(printer);
        let hdc = unsafe { CreateDCW(driver.as_ptr(), device.as_ptr(), null(), null()) };
        if hdc.is_null() {
            return Err(format!(
                "The printer \"{printer}\" couldn't be opened (error {}).",
                last_error()
            ));
        }
        let result = spool(hdc, pdf, pages, copies.max(1), rotation, doc_name, Some(output));
        unsafe {
            DeleteDC(hdc);
        }
        result
    }

    /// Spools the pages to an already-open printer device context.
    fn spool(
        hdc: Hdc,
        pdf: &Pdf,
        pages: &[usize],
        copies: u32,
        rotation: u16,
        doc_name: &str,
        output: Option<&Path>,
    ) -> Result<(), String> {
        let printable_w = unsafe { GetDeviceCaps(hdc, HORZRES) };
        let printable_h = unsafe { GetDeviceCaps(hdc, VERTRES) };
        let dpi_x = unsafe { GetDeviceCaps(hdc, LOGPIXELSX) }.max(72);
        let dpi_y = unsafe { GetDeviceCaps(hdc, LOGPIXELSY) }.max(72);
        if printable_w <= 0 || printable_h <= 0 {
            return Err("The printer didn't report a printable page area.".to_owned());
        }

        // Render at up to 200 dpi (capped further for very large pages) and let GDI scale to
        // the printer's exact printable area. This keeps memory use modest on 600+ dpi drivers.
        let target_dpi = dpi_x.max(dpi_y).min(200) as f32;
        let scale = target_dpi / 72.0;

        let wide_name = wide(doc_name);
        let wide_output = output.map(|p| {
            p.as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect::<Vec<u16>>()
        });
        let doc_info = DocInfoW {
            cb_size: std::mem::size_of::<DocInfoW>() as i32,
            lpsz_doc_name: wide_name.as_ptr(),
            lpsz_output: wide_output.as_ref().map_or(null(), |v| v.as_ptr()),
            lpsz_datatype: null(),
            fw_type: 0,
        };

        unsafe {
            SetStretchBltMode(hdc, HALFTONE);
            SetBrushOrgEx(hdc, 0, 0, null_mut());
        }

        let job = unsafe { StartDocW(hdc, &doc_info) };
        if job <= 0 {
            return Err(format!(
                "Windows couldn't start the print job (error {}). Check that the printer is switched on and try again.",
                last_error()
            ));
        }

        let mut failure: Option<String> = None;
        'copies: for _ in 0..copies {
            for &page_index in pages {
                // The page's unscaled size in points decides how much we can render.
                let Some(slot) = pdf.pages().get(page_index) else {
                    failure = Some(format!("Page {} isn't in this document.", page_index + 1));
                    break 'copies;
                };
                let (w_pt, h_pt) = slot.render_dimensions();
                let mut page_scale = scale;
                let longest = (w_pt.max(h_pt) * page_scale).max(1.0);
                if longest > 3200.0 {
                    page_scale *= 3200.0 / longest;
                }
                let pixels = (w_pt * page_scale * h_pt * page_scale).max(1.0);
                if pixels > 10_000_000.0 {
                    page_scale *= (10_000_000.0 / pixels).sqrt();
                }

                let rendered = match render_page_rgba(pdf, page_index, page_scale, rotation) {
                    Ok(page) => page,
                    Err(message) => {
                        failure = Some(format!(
                            "Page {} couldn't be prepared for printing: {message}",
                            page_index + 1
                        ));
                        break 'copies;
                    }
                };
                let (rgba, width, height) = rendered;
                let mut bgra = vec![0u8; rgba.len()];
                for (src, dst) in rgba.chunks_exact(4).zip(bgra.chunks_exact_mut(4)) {
                    dst[0] = src[2];
                    dst[1] = src[1];
                    dst[2] = src[0];
                    dst[3] = 255;
                }
                let bmi = BitmapInfo {
                    bmi_header: BitmapInfoHeader {
                        bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                        bi_width: width as i32,
                        // Negative height means a top-down bitmap.
                        bi_height: -(height as i32),
                        bi_planes: 1,
                        bi_bit_count: 32,
                        bi_compression: BI_RGB,
                        bi_size_image: width.saturating_mul(height).saturating_mul(4),
                        bi_x_pels_per_meter: 0,
                        bi_y_pels_per_meter: 0,
                        bi_clr_used: 0,
                        bi_clr_important: 0,
                    },
                    bmi_colors: [RgbQuad {
                        rgb_blue: 0,
                        rgb_green: 0,
                        rgb_red: 0,
                        rgb_reserved: 0,
                    }],
                };

                // Fit the page inside the printable area, centred, keeping its aspect ratio.
                let fit = (printable_w as f32 / width as f32)
                    .min(printable_h as f32 / height as f32);
                let dest_w = ((width as f32 * fit).round() as i32).clamp(1, printable_w);
                let dest_h = ((height as f32 * fit).round() as i32).clamp(1, printable_h);
                let dest_x = (printable_w - dest_w) / 2;
                let dest_y = (printable_h - dest_h) / 2;

                unsafe {
                    if StartPage(hdc) <= 0 {
                        failure = Some(format!(
                            "The printer stopped before page {} could start (error {}).",
                            page_index + 1,
                            last_error()
                        ));
                        break 'copies;
                    }
                    let lines = StretchDIBits(
                        hdc,
                        dest_x,
                        dest_y,
                        dest_w,
                        dest_h,
                        0,
                        0,
                        width as i32,
                        height as i32,
                        bgra.as_ptr() as *const c_void,
                        &bmi,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                    if lines <= 0 {
                        failure = Some(format!(
                            "The printer didn't accept page {} (error {}).",
                            page_index + 1,
                            last_error()
                        ));
                        EndPage(hdc);
                        break 'copies;
                    }
                    if EndPage(hdc) <= 0 {
                        failure = Some(format!(
                            "The printer couldn't finish page {} (error {}).",
                            page_index + 1,
                            last_error()
                        ));
                        break 'copies;
                    }
                }
            }
        }

        if let Some(message) = failure {
            unsafe {
                AbortDoc(hdc);
            }
            return Err(message);
        }

        let finished = unsafe { EndDoc(hdc) };
        if finished <= 0 {
            unsafe {
                AbortDoc(hdc);
            }
            return Err(format!(
                "Windows couldn't finish the print job (error {}).",
                last_error()
            ));
        }
        Ok(())
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    /// Spools pages 1 and 3 through the Microsoft Print to PDF driver into a real file,
    /// proving the print dialog's device context + GDI page drawing path end to end.
    #[test]
    fn print_to_pdf_driver_writes_a_readable_two_page_pdf() {
        // GitHub's hosted runners have no interactive print spooler session, so the
        // "Microsoft Print to PDF" driver can wait forever for a dialog there. The check runs
        // on a normal Windows desktop (or locally with CI unset).
        if std::env::var_os("CI").is_some() {
            eprintln!("skipping the Microsoft Print to PDF check in CI");
            return;
        }
        let pdf = Pdf::new(include_bytes!("../assets/sample.pdf").to_vec()).expect("sample parses");
        let output = std::env::temp_dir().join("paperlane-print-check.pdf");
        let _ = std::fs::remove_file(&output);

        print_to_file(
            &pdf,
            &[0, 2],
            1,
            0,
            "Paperlane print check",
            "Microsoft Print to PDF",
            &output,
        )
        .expect("spooling to Microsoft Print to PDF succeeds");

        let bytes = std::fs::read(&output).expect("printed PDF exists");
        assert!(bytes.starts_with(b"%PDF"), "printed output is not a PDF");
        assert!(bytes.len() > 10_000, "printed PDF is suspiciously small: {} bytes", bytes.len());
        let printed = Pdf::new(bytes).expect("printed PDF parses");
        assert_eq!(printed.pages().len(), 2, "two pages should have been printed");
        if let Some(keep) = std::env::var_os("PAPERLANE_PRINT_CHECK_OUT") {
            // Optional: keep a copy of the spooled PDF for inspection.
            let keep = std::path::PathBuf::from(keep);
            if let Some(parent) = keep.parent() {
                std::fs::create_dir_all(parent).expect("create folder for kept print output");
            }
            std::fs::copy(&output, &keep).expect("copy printed PDF for inspection");
        }
        let _ = std::fs::remove_file(&output);
    }
}
