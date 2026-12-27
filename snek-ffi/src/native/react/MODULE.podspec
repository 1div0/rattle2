# Written by `snek ffi`: React Native's module `MODULE` for iOS. Do not edit.
require "json"

package = JSON.parse(File.read(File.join(__dir__, "package.json")))

Pod::Spec.new do |s|
  s.name = "MODULE"
  s.version = package["version"]
  s.summary = package["description"]
  s.homepage = package["homepage"] || "https://www.npmjs.com/package/#{package["name"]}"
  s.license = package["license"] || "UNLICENSED"
  s.authors = package["author"] || "snek ffi"
  s.platforms = { :ios => [min_ios_version_supported, "16.0"].max_by { |it| Gem::Version.new(it) } }
  s.source = { :git => s.homepage, :tag => s.version.to_s }
  s.source_files = "cpp/*.{h,hpp,cpp}", "ios/*.mm"
  s.private_header_files = "cpp/*.{h,hpp}"
  s.vendored_frameworks = "libs/LIBRARY.xcframework"
  install_modules_dependencies(s)
end
