// Prints a page to a PDF with what macOS has itself: osascript -l JavaScript -e <this> PAGE COPY.
// It goes on until it is stopped, for only the file tells when it is written.
ObjC.import("AppKit");
ObjC.import("WebKit");

function run([page, copy]) {
    $.NSApplication.sharedApplication.setActivationPolicy($.NSApplicationActivationPolicyProhibited);
    const html = $.NSString.stringWithContentsOfFileEncodingError(page, $.NSUTF8StringEncoding, $());
    // WebKit leaves the size and the margins of the sheets to whoever prints.
    const sheet = (/@page[^{]*\{([^}@]*)/.exec(html.js) || ["", ""])[1];
    const points = { pt: 1, px: 0.75, mm: 72 / 25.4, cm: 72 / 2.54, in: 72 };
    const lengths = (name, usual) => {
        const value = (new RegExp(`(?:^|;)${name}:([^;]*)`).exec(sheet) || ["", ""])[1];
        const all = [...value.matchAll(/([\d.]+)(pt|px|mm|cm|in)/g)].map((it) => it[1] * points[it[2]]);
        return all.length ? all : usual;
    };
    const [width, height] = lengths("size", [595.3, 841.9]);
    const margins = lengths("margin", [72, 72, 72, 72]);
    const [top, right, bottom, left] = ["top", "right", "bottom", "left"]
        .map((side, at) => lengths(`margin-${side}`, [margins[at]])[0]);

    const frame = $.NSMakeRect(0, 0, width, height);
    const window = $.NSWindow.alloc.initWithContentRectStyleMaskBackingDefer(frame, 0, $.NSBackingStoreBuffered, false);
    const web = $.WKWebView.alloc.initWithFrame(frame);
    window.contentView = web;
    const wait = () => $.NSRunLoop.currentRunLoop.runUntilDate($.NSDate.dateWithTimeIntervalSinceNow(0.05));
    web.loadHTMLStringBaseURL(html, $());
    do wait(); while (web.loading);

    const info = $.NSPrintInfo.alloc.initWithDictionary($({}));
    info.paperSize = $.NSMakeSize(width, height);
    [info.topMargin, info.rightMargin, info.bottomMargin, info.leftMargin] = [top, right, bottom, left];
    info.horizontallyCentered = info.verticallyCentered = false;
    info.jobDisposition = $.NSPrintSaveJob;
    info.dictionary.setObjectForKey($.NSURL.fileURLWithPath(copy), $.NSPrintJobSavingURL);
    const job = web.printOperationWithPrintInfo(info);
    job.showsPrintPanel = job.showsProgressPanel = false;
    job.view.frame = frame;
    job.runOperationModalForWindowDelegateDidRunSelectorContextInfo(window, $(), $(), $());
    for (;;) wait();
}
