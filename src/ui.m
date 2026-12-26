// AppKit is loaded only by window(). All controls and calls are main-thread only.
// Avoid a link-time dependency on GUI frameworks in the command line interpreter.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
#include <dlfcn.h>
#include <pthread.h>
#define CLS(n) ((Class)objc_getClass(#n))
static NSString *str(const char *s) { return [CLS(NSString) stringWithUTF8String:s]; }
static id json(const char *s) {
    NSData *d = [str(s) dataUsingEncoding:NSUTF8StringEncoding];
    return [CLS(NSJSONSerialization) JSONObjectWithData:d options:0 error:NULL];
}
static NSApplication *app;
static NSWindow *win;
static NSTextField *field, *message;
static NSTableView *table;
static NSImageView *chart;
static NSArray *rows;
static NSMutableArray *buttons;
static NSData *input;
static id controller;
static NSInteger choice;
static BOOL waiting;
static void clicked(id self, SEL sel, NSButton *sender) {
    choice = sender.tag;
    if (waiting) [app stopModalWithCode:choice];
}
static BOOL closing(id self, SEL sel, NSWindow *sender) {
    choice = 0;
    if (waiting) [app stopModalWithCode:0];
    return NO;
}
static NSInteger countRows(id self, SEL sel, NSTableView *view) { return rows.count; }
static id cell(id self, SEL sel, NSTableView *view, NSTableColumn *column, NSInteger row) {
    NSInteger col = [(NSString *)column.identifier integerValue];
    if (row < 0 || row >= (NSInteger)rows.count) return nil;
    return [rows[row] objectAtIndex:col];
}
static void installController(void) {
    if (controller) return;
    Class cls = objc_allocateClassPair(CLS(NSObject), "TaiWindowController", 0);
    class_addMethod(cls,sel_registerName("clicked:"),(IMP)clicked,"v@:@");
    class_addMethod(cls,sel_registerName("windowShouldClose:"),(IMP)closing,"B@:@");
    class_addMethod(cls,sel_registerName("numberOfRowsInTableView:"),(IMP)countRows,"q@:@");
    class_addMethod(cls,sel_registerName("tableView:objectValueForTableColumn:row:"),(IMP)cell,"@@:@@q");
    objc_registerClassPair(cls);
    controller = [cls new];
}
static NSTextField *label(NSString *s,NSRect frame,CGFloat size,CGFloat weight) {
    NSTextField *l = [CLS(NSTextField) labelWithString:s];
    l.frame = frame;
    l.font = [CLS(NSFont) systemFontOfSize:size weight:weight];
    l.lineBreakMode = NSLineBreakByTruncatingTail;
    [win.contentView addSubview:l];
    return l;
}
static void menu(void) {
    NSMenu *bar = [CLS(NSMenu) new];
    NSMenuItem *main = [bar addItemWithTitle:str("Tai") action:NULL keyEquivalent:str("")];
    NSMenu *file = [[CLS(NSMenu) alloc] initWithTitle:str("Tai")];
    main.submenu = file;
    for (const char *key="wq"; *key; ++key) {
        char k[]={*key,0};
        NSMenuItem *item=[file addItemWithTitle:str(*key=='w'?"Close":"Quit") action:@selector(performClose:) keyEquivalent:str(k)];
        item.target=win;
    }
    NSMenuItem *edit = [bar addItemWithTitle:str("Edit") action:NULL keyEquivalent:str("")];
    NSMenu *m = [[CLS(NSMenu) alloc] initWithTitle:str("Edit")];
    edit.submenu=m;
    [m addItemWithTitle:str("Cut") action:@selector(cut:) keyEquivalent:str("x")];
    [m addItemWithTitle:str("Copy") action:@selector(copy:) keyEquivalent:str("c")];
    [m addItemWithTitle:str("Paste") action:@selector(paste:) keyEquivalent:str("v")];
    [m addItemWithTitle:str("Select All") action:@selector(selectAll:) keyEquivalent:str("a")];
    app.mainMenu=bar;
}
int tai_ui_open(const char *config,int test) {
    if (!pthread_main_np() || win) return -2;
    @autoreleasepool {
        @try {
            static void *kit;
            if (!kit) kit=dlopen("/System/Library/Frameworks/AppKit.framework/AppKit",RTLD_NOW|RTLD_LOCAL);
            if (!kit) return -1;
            app=[CLS(NSApplication) sharedApplication];
            [app setActivationPolicy:test?NSApplicationActivationPolicyAccessory:NSApplicationActivationPolicyRegular];
            installController();
            NSDictionary *d=json(config);
            NSArray *headers=d[str("headers")];
            // Where the chart is, as wide as the rest and as high as most charts.
            CGFloat room=[d[str("chart")] boolValue]?363:0;
            CGFloat h=(headers.count?478:246)+room;
            win=[[CLS(NSWindow) alloc] initWithContentRect:NSMakeRect(0,0,660,h)
                styleMask:NSWindowStyleMaskTitled|NSWindowStyleMaskClosable|NSWindowStyleMaskMiniaturizable backing:NSBackingStoreBuffered defer:NO];
            win.releasedWhenClosed=NO;
            win.title=d[str("title")];
            win.delegate=controller;
            [win center];
            label(d[str("label")],NSMakeRect(26,h-56,608,34),21,0.3);
            field=[[CLS(NSTextField) alloc] initWithFrame:NSMakeRect(26,h-105,608,34)];
            field.font=[CLS(NSFont) systemFontOfSize:17];
            field.placeholderString=d[str("placeholder")];
            field.bezelStyle=NSTextFieldRoundedBezel;
            [win.contentView addSubview:field];
            buttons=[CLS(NSMutableArray) new];
            CGFloat x=22;
            for (NSString *title in d[str("buttons")]) {
                NSButton *b=[CLS(NSButton) buttonWithTitle:title target:controller action:sel_registerName("clicked:")];
                b.tag=buttons.count+1;
                b.controlSize=NSControlSizeLarge;
                if (buttons.count==0) b.keyEquivalent=str("\r");
                [b sizeToFit];
                CGFloat width=MAX(98,b.frame.size.width+8);
                if (x+width>645) return -3;
                b.frame=NSMakeRect(x,h-158,width,40);
                [win.contentView addSubview:b];
                [buttons addObject:b];
                x+=width+4;
            }
            message=label(str(""),NSMakeRect(26,h-201,608,30),15,0.0);
            message.textColor=[CLS(NSColor) secondaryLabelColor];
            if (room) {
                chart=[[CLS(NSImageView) alloc] initWithFrame:NSMakeRect(26,h-201-room,608,room-8)];
                chart.imageScaling=NSImageScaleProportionallyUpOrDown;
                [win.contentView addSubview:chart];
            }
            if (headers.count) {
                NSScrollView *scroll=[[CLS(NSScrollView) alloc] initWithFrame:NSMakeRect(26,24,608,h-234-room)];
                scroll.hasVerticalScroller=YES;
                scroll.borderType=NSBezelBorder;
                table=[[CLS(NSTableView) alloc] initWithFrame:scroll.bounds];
                table.usesAlternatingRowBackgroundColors=YES;
                table.allowsMultipleSelection=NO;
                table.rowHeight=28;
                NSInteger i=0;
                for (NSString *name in headers) {
                    char idbuf[24]; snprintf(idbuf,sizeof idbuf,"%ld",(long)i++);
                    NSTableColumn *col=[[CLS(NSTableColumn) alloc] initWithIdentifier:str(idbuf)];
                    col.editable=NO;
                    col.title=name;
                    col.width=584.0/headers.count;
                    [table addTableColumn:col];
                }
                table.dataSource=controller;
                scroll.documentView=table;
                [win.contentView addSubview:scroll];
            }
            if (!test) {
                menu();
                [app finishLaunching];
                [win makeKeyAndOrderFront:nil];
                [win makeFirstResponder:field];
                [app activateIgnoringOtherApps:YES];
            }
            return win?0:-1;
        } @catch (id e) { return -1; }
    }
}
int tai_ui_update(const char *update) {
    @autoreleasepool {
        @try {
            NSDictionary *d=json(update);
            NSString *text=d[str("text")];
            if (text) field.stringValue=text;
            message.stringValue=d[str("message")];
            message.toolTip=message.stringValue;
            if (d[str("rows")]) {
                rows=d[str("rows")];
                [table deselectAll:nil];
                [table reloadData];
            }
            if (d[str("chart")]) {
                NSImage *image=[[CLS(NSImage) alloc] initWithData:[d[str("chart")] dataUsingEncoding:NSUTF8StringEncoding]];
                if (!image || !chart) return -1;
                chart.image=image;
            }
            [win displayIfNeeded];
            return 0;
        } @catch (id e) { return -1; }
    }
}
int tai_ui_next(const char *script,const char **text,size_t *length,long *selected) {
    @autoreleasepool {
        @try {
            choice=-1;
            if (script) {
                NSDictionary *action=json(script);
                NSInteger idx=[action[str("button")] integerValue];
                NSInteger row=[action[str("row")] integerValue];
                if (row >= (NSInteger)rows.count || idx >= (NSInteger)buttons.count) return -1;
                if (action[str("text")]) field.stringValue=action[str("text")];
                if (row>=0) [table selectRowIndexes:[CLS(NSIndexSet) indexSetWithIndex:row] byExtendingSelection:NO];
                if (idx<0) [win performClose:nil];
                else [buttons[idx] performClick:nil];
            } else {
                waiting=YES;
                [app runModalForWindow:win];
                waiting=NO;
            }
            input=[field.stringValue dataUsingEncoding:NSUTF8StringEncoding];
            if (!input) return -1;
            *text=input.bytes;
            *length=input.length;
            *selected=table?table.selectedRow:-1;
            return (int)choice;
        } @catch (id e) { waiting=NO; return -1; }
    }
}
void tai_ui_close(void) {
    @autoreleasepool {
        @try {
            table.dataSource=nil;
            win.delegate=nil;
            [win orderOut:nil];
            [win close];
            app.mainMenu=nil;
            [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        } @catch(id e) {}
        win=nil; field=nil; message=nil; buttons=nil; rows=nil; table=nil; chart=nil; input=nil;
    }
}
