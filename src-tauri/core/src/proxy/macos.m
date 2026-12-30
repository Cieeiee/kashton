#import <Foundation/Foundation.h>
#import <SystemConfiguration/SystemConfiguration.h>
#import <Security/Authorization.h>

static NSString *primaryService(void) {
    for (NSString *family in @[@"IPv4", @"IPv6"]) {
        NSString *key = [@"State:/Network/Global/" stringByAppendingString:family];
        NSDictionary *state = CFBridgingRelease(SCDynamicStoreCopyValue(NULL, (__bridge CFStringRef)key));
        NSString *service = state[@"PrimaryService"];
        if (service) return service;
    }
    return nil;
}

// Only export/replace keys owned by the switch. Preserve exceptions, PAC URL,
// FTP, and other preferences even if they change while the switch is on.
static NSArray *proxyKeys(void) {
    return @[@"HTTPEnable", @"HTTPProxy", @"HTTPPort", @"HTTPUser",
             @"HTTPSEnable", @"HTTPSProxy", @"HTTPSPort", @"HTTPSUser",
             @"SOCKSEnable", @"SOCKSProxy", @"SOCKSPort", @"SOCKSUser",
             @"ProxyAutoConfigEnable", @"ProxyAutoDiscoveryEnable"];
}

static id proxyProtocol(SCPreferencesRef prefs, NSString *serviceID) {
    if (!prefs || !serviceID) return nil;
    SCNetworkServiceRef service = SCNetworkServiceCopy(prefs, (__bridge CFStringRef)serviceID);
    if (!service) return nil;
    SCNetworkProtocolRef protocol = SCNetworkServiceCopyProtocol(service, kSCNetworkProtocolTypeProxies);
    CFRelease(service);
    return CFBridgingRelease(protocol);
}

char *mihomo_read_proxy(const char *service) {
    @autoreleasepool {
        NSString *serviceID = service ? [NSString stringWithUTF8String:service] : primaryService();
        SCPreferencesRef prefs = SCPreferencesCreate(NULL, CFSTR("Kashton"), NULL);
        if (!prefs) return NULL;
        id protocol = proxyProtocol(prefs, serviceID);
        NSMutableDictionary *values = [NSMutableDictionary dictionary];
        if (protocol) {
            NSDictionary *config = (__bridge NSDictionary *)SCNetworkProtocolGetConfiguration(
                (__bridge SCNetworkProtocolRef)protocol);
            for (NSString *key in proxyKeys()) values[key] = config[key];
        }
        CFRelease(prefs);
        if (!protocol) return NULL;
        NSData *data = [NSJSONSerialization dataWithJSONObject:@{@"service": serviceID, @"values": values}
                                                       options:0 error:nil];
        NSString *json = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
        return json ? strdup(json.UTF8String) : NULL;
    }
}

bool mihomo_write_proxy(const char *json) {
    @autoreleasepool {
        NSData *data = [NSData dataWithBytes:json length:strlen(json)];
        NSDictionary *settings = [NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
        if (!settings) return false;
        AuthorizationRef auth = NULL;
        if (AuthorizationCreate(NULL, NULL, kAuthorizationFlagDefaults, &auth) != errAuthorizationSuccess)
            return false;
        SCPreferencesRef prefs = SCPreferencesCreateWithAuthorization(NULL, CFSTR("Kashton"), NULL, auth);
        bool ok = false;
        if (prefs && SCPreferencesLock(prefs, false)) {
            __attribute__((objc_precise_lifetime)) id owner = proxyProtocol(prefs, settings[@"service"]);
            SCNetworkProtocolRef protocol = (__bridge SCNetworkProtocolRef)owner;
            if (protocol) {
                NSDictionary *config = (__bridge NSDictionary *)SCNetworkProtocolGetConfiguration(protocol);
                NSMutableDictionary *next = [config mutableCopy] ?: [NSMutableDictionary dictionary];
                for (NSString *key in proxyKeys()) next[key] = settings[@"values"][key];
                ok = SCNetworkProtocolSetConfiguration(protocol, (__bridge CFDictionaryRef)next)
                    && SCPreferencesCommitChanges(prefs) && SCPreferencesApplyChanges(prefs);
            }
            SCPreferencesUnlock(prefs);
        }
        if (prefs) CFRelease(prefs);
        AuthorizationFree(auth, kAuthorizationFlagDefaults);
        return ok;
    }
}
