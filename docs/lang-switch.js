// Language button in the top bar: opens the same page in the other book.
// Both books (site/vi, site/en) use the same file names, so only the folder changes.
// build.sh copies this file into each book.
(function () {
  var m = location.pathname.match(/\/(vi|en)\/([^\/]*)$/);
  var bar = document.querySelector(".right-buttons");
  if (!m || !bar) return;
  var other = m[1] === "vi" ? "en" : "vi";
  var a = document.createElement("a");
  a.href = "../" + other + "/" + (m[2] || "index.html");
  a.textContent = other === "en" ? "English" : "Tiếng Việt";
  a.title = other === "en" ? "Read this page in English" : "Đọc trang này bằng tiếng Việt";
  a.style.cssText = "font-size:1.4rem;margin:0 8px;text-decoration:none;";
  bar.insertBefore(a, bar.firstChild);
})();
