# 投屏窗口图标已确认

2026-11-04，用户在看到 A／B／C 三版真实初稿后选择：

> A的设计挺好，但是能不能换成跟B一样的浅色底呢，这样跟主程序图标才搭啊

采用 A「双屏叠映」的双屏构成，底色换成 B 和主程序相同的瓷白渐变 `#FFFFFF` → `#EDEFF2`。保留铜橙色与原字母 r 路径，屏幕内部亦采用瓷白底；外层边线同步使用主程序的浅底边线。

已展示原稿：`comparison-light.png`、`comparison-dark.png`、`dir-1-light.png`、`dir-2-light.png`、`dir-3-light.png`；另外三张在 `thumbs-light.png`。这些文件保留探索时的深底 A，不覆盖历史。

正式源为 `../../src-tauri/icons/mirror.svg`，PNG 为同目录 `mirror.png`。浅底迭代是用户指定的既有方向修改，直接接入，无需再次选择。最终展示板为 `approved.html` 与 `approved-light.png`／`approved-dark.png`。

接入普通投屏、应用独立投屏和录屏预览；主程序的 `icon.*` 保持用户已选的产品图标 A。

用户进一步要求：

> 图标我看了下，再改下，里面那个带 r 的图标也不要黑底，改成浅底

正式图标内外均使用同一瓷白渐变，铜橙色 r 和铜橙屏幕边框保持不变。
