# Microsoft Edge WebView2

The Windows package redistributes Microsoft's x64 `WebView2Loader.dll` from the
[Microsoft.Web.WebView2 SDK, version 1.0.3800.47](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47).
Copyright Microsoft Corporation. All rights reserved. The Microsoft Software License Terms
from the SDK are included in the package as `WebView2-LICENSE.txt`.

The loader finds the installed Microsoft Edge WebView2 Runtime. Microsoft maintains and
updates that runtime. SoftPresenter's Windows package contains the loader.

The Rust bindings are [webview2-com](https://crates.io/crates/webview2-com), under the MIT
licence.
